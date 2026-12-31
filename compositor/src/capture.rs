// SPDX-License-Identifier: GPL-3.0-or-later
//! Pictures of screens and windows: screenshots, previews, recording, sharing.

use std::io::Write;
use std::time::Duration;

use iterum_ipc::Target;
use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::{Bind, Color32F, ExportMem, Offscreen};
use smithay::output::{Output, WeakOutput};
use smithay::reexports::wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1;
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_shm::Format;
use smithay::utils::{Buffer, Physical, Rectangle, Size, Transform};
use smithay::wayland::foreign_toplevel_list::ForeignToplevelHandle;
use smithay::wayland::image_capture_source::{
    ImageCaptureSource, ImageCaptureSourceHandler, OutputCaptureSourceHandler, OutputCaptureSourceState, ToplevelCaptureSourceHandler,
    ToplevelCaptureSourceState,
};
use smithay::wayland::image_copy_capture::{
    BufferConstraints, CaptureFailureReason, Frame, ImageCopyCaptureHandler, ImageCopyCaptureState, Session, SessionRef,
};
use smithay::wayland::shm::with_buffer_contents_mut;

use crate::geometry::{Rect, rect};
use crate::render::{Elem, For, RenderError, render_into};
use crate::state::State;

/// Programs that record, and pictures they wait for.
#[derive(Default)]
pub struct Captures {
    sessions: Vec<Session>,
    waiting: Vec<(SessionRef, Frame)>,
    /// The same for programs that use the older protocol.
    pub copies: Vec<(ZwlrScreencopyFrameV1, WlBuffer)>,
}

#[derive(Clone, Debug)]
enum What {
    Screen(WeakOutput),
    Window(u64),
}

pub struct Pixels {
    data: Vec<u8>,
    size: Size<i32, Physical>,
}

/// Draws elements and reads the result back as RGBA.
fn read_back(
    renderer: &mut GlesRenderer,
    elements: &[Elem],
    size: Size<i32, Physical>,
    scale: f64,
    back: Color32F,
) -> Result<Pixels, RenderError> {
    let area: Size<i32, Buffer> = (size.w.max(1), size.h.max(1)).into();
    let mut texture: GlesTexture = renderer.create_buffer(Fourcc::Abgr8888, area)?;
    render_into(renderer, &mut texture, elements, size, scale, back)?;
    let frame = renderer.bind(&mut texture)?;
    let mapping = renderer.copy_framebuffer(&frame, Rectangle::from_size(area), Fourcc::Abgr8888)?;
    let data = renderer.map_texture(&mapping)?.to_vec();
    Ok(Pixels { data, size })
}

/// Copies a picture, or the part of it that begins at `from`, into the memory of a program.
pub fn fill(buffer: &WlBuffer, picture: &Pixels, from: (i32, i32)) -> bool {
    let copied = with_buffer_contents_mut(buffer, |data, length, info| {
        // SAFETY: Smithay gives a pointer to `length` bytes of the program's memory, valid inside this closure.
        #[allow(unsafe_code)]
        let bytes = unsafe { std::slice::from_raw_parts_mut(data, length) };
        let swap = matches!(info.format, Format::Xrgb8888 | Format::Argb8888);
        let (w, h) = (info.width.min(picture.size.w - from.0), info.height.min(picture.size.h - from.1));
        if w <= 0 || h <= 0 {
            return false;
        }
        for y in 0..h {
            let at = (((y + from.1) * picture.size.w + from.0) * 4) as usize;
            let to = (info.offset + y * info.stride) as usize;
            let n = (w * 4) as usize;
            let (Some(source), Some(target)) = (picture.data.get(at..at + n), bytes.get_mut(to..to + n)) else { return false };
            target.copy_from_slice(source);
            if swap {
                for p in target.as_chunks_mut::<4>().0 {
                    p.swap(0, 2);
                }
            }
        }
        true
    });
    matches!(copied, Ok(true))
}

/// Makes a picture smaller by averaging, for previews.
fn shrink(p: Pixels, max: (u32, u32)) -> Pixels {
    let (w, h) = (p.size.w as u32, p.size.h as u32);
    let k = (f64::from(max.0.max(1)) / f64::from(w)).min(f64::from(max.1.max(1)) / f64::from(h));
    if k >= 1.0 {
        return p;
    }
    let to = (((f64::from(w) * k) as u32).max(1), ((f64::from(h) * k) as u32).max(1));
    let Some(image) = image::RgbaImage::from_raw(w, h, p.data) else { return Pixels { data: vec![], size: (0, 0).into() } };
    let small = image::imageops::thumbnail(&image, to.0, to.1);
    Pixels { size: (to.0 as i32, to.1 as i32).into(), data: small.into_raw() }
}

impl State {
    pub fn picture_of(&mut self, target: &Target, pointer: bool) -> Result<Pixels, String> {
        if self.lock.active {
            return Err("The screen is locked.".into());
        }
        let gone = || "It is gone.".to_string();
        let fail = |e: RenderError| format!("The picture couldn't be made: {e}");
        match target {
            Target::Window(id) => {
                let w = self.win(*id).ok_or_else(gone)?;
                let scale = self.screen(&w.screen).map_or(1.0, crate::screens::Screen::scale);
                self.with_renderer(|s, r| {
                    let (e, size) = s.window_picture(r, *id, scale).ok_or_else(gone)?;
                    read_back(r, &e, size, scale, Color32F::TRANSPARENT).map_err(fail)
                })
                .ok_or_else(gone)?
            }
            Target::Screen(name) => {
                let s = self.screen(name).ok_or_else(gone)?;
                let (scale, area) = (s.scale(), s.rect);
                let size = area.size.to_physical_precise_round(scale);
                self.with_renderer(|s, r| {
                    let (e, back) = s.scene(r, name, For::Capture { pointer });
                    read_back(r, &e, size, scale, back).map_err(fail)
                })
                .ok_or_else(gone)?
            }
            Target::Area { x, y, width, height } => {
                let area = rect(*x, *y, *width, *height);
                self.area_picture(area, pointer)
            }
        }
    }

    /// Part of the desktop, which can lie on several screens.
    fn area_picture(&mut self, area: Rect, pointer: bool) -> Result<Pixels, String> {
        let hit: Vec<(String, Rect, f64)> =
            self.screens.iter().filter(|s| s.rect.overlaps(area)).map(|s| (s.name.clone(), s.rect, s.scale())).collect();
        let scale = hit.iter().map(|(.., s)| *s).fold(0.0, f64::max);
        if hit.is_empty() || area.size.w <= 0 || area.size.h <= 0 {
            return Err("There is nothing at that place.".into());
        }
        let size: Size<i32, Physical> = area.size.to_physical_precise_round(scale);
        let mut out = image::RgbaImage::new(size.w as u32, size.h as u32);
        for (name, r, own) in hit {
            let p = self.picture_of(&Target::Screen(name), pointer)?;
            let Some(mut image) = image::RgbaImage::from_raw(p.size.w as u32, p.size.h as u32, p.data) else { continue };
            if (own - scale).abs() > 0.01 {
                let k = scale / own;
                image = image::imageops::resize(
                    &image,
                    (f64::from(p.size.w) * k) as u32,
                    (f64::from(p.size.h) * k) as u32,
                    image::imageops::FilterType::Triangle,
                );
            }
            let at = (r.loc - area.loc).to_f64().to_physical(scale);
            image::imageops::overlay(&mut out, &image, at.x.round() as i64, at.y.round() as i64);
        }
        Ok(Pixels { size, data: out.into_raw() })
    }

    pub fn capture_to_file(&mut self, target: &Target, max_width: u32, max_height: u32, path: &str) -> Result<(u32, u32), String> {
        let mut p = self.picture_of(target, false)?;
        if max_width > 0 && max_height > 0 {
            p = shrink(p, (max_width, max_height));
        }
        let write = || -> std::io::Result<()> {
            let mut f = std::fs::File::create(path)?;
            f.write_all(&p.data)
        };
        write().map_err(|e| format!("{path}: {e}"))?;
        Ok((p.size.w as u32, p.size.h as u32))
    }

    fn constraints(&self, what: &What) -> Option<BufferConstraints> {
        let size: Size<i32, Physical> = match what {
            What::Screen(o) => {
                let o = o.upgrade()?;
                let s = self.screen_of(&o)?;
                s.rect.size.to_physical_precise_round(s.scale())
            }
            What::Window(id) => {
                let w = self.win(*id)?;
                w.window.geometry().size.to_physical_precise_round(self.screen(&w.screen).map_or(1.0, crate::screens::Screen::scale))
            }
        };
        Some(BufferConstraints {
            size: (size.w.max(1), size.h.max(1)).into(),
            shm: vec![Format::Xrgb8888, Format::Argb8888, Format::Abgr8888, Format::Xbgr8888],
            dma: None,
        })
    }

    /// Hands out pictures to programs that record a screen that was just drawn.
    pub fn serve_captures(&mut self, screen: &str) {
        self.serve_copies(screen);
        let ready = self.captures.waiting.iter().any(|(s, _)| self.concerns(s, screen));
        if !ready {
            return;
        }
        let all = std::mem::take(&mut self.captures.waiting);
        for (session, frame) in all {
            if self.concerns(&session, screen) {
                self.give(&session, frame);
            } else {
                self.captures.waiting.push((session, frame));
            }
        }
    }

    pub fn capture_changed(&mut self, id: u64) {
        let hit =
            self.captures.waiting.iter().any(|(s, _)| matches!(s.source().user_data().get::<What>(), Some(What::Window(w)) if *w == id));
        if hit {
            let all = std::mem::take(&mut self.captures.waiting);
            for (session, frame) in all {
                if matches!(session.source().user_data().get::<What>(), Some(What::Window(w)) if *w == id) {
                    self.give(&session, frame);
                } else {
                    self.captures.waiting.push((session, frame));
                }
            }
        }
    }

    fn concerns(&self, session: &SessionRef, screen: &str) -> bool {
        match session.source().user_data().get::<What>() {
            Some(What::Screen(o)) => o.upgrade().is_none_or(|o| o.name() == screen),
            Some(What::Window(id)) => self.win(*id).is_none_or(|w| w.screen == screen),
            None => true,
        }
    }

    fn give(&mut self, session: &SessionRef, frame: Frame) {
        let what = session.source().user_data().get::<What>().cloned();
        let target = match &what {
            Some(What::Screen(o)) => o.upgrade().map(|o| Target::Screen(o.name())),
            Some(What::Window(id)) => Some(Target::Window(*id)),
            None => None,
        };
        let Some(target) = target else {
            frame.fail(CaptureFailureReason::Stopped);
            return;
        };
        // Windows change size; the program must then offer a new buffer.
        let now = what.as_ref().and_then(|w| self.constraints(w));
        if let (Some(now), Some(old)) = (&now, session.current_constraints())
            && now.size != old.size
        {
            session.update_constraints(now.clone());
            frame.fail(CaptureFailureReason::BufferConstraints);
            return;
        }
        let picture = match self.picture_of(&target, session.draw_cursor()) {
            Ok(p) => p,
            Err(_) => {
                frame.fail(CaptureFailureReason::Unknown);
                return;
            }
        };
        if fill(&frame.buffer(), &picture, (0, 0)) {
            let now: Duration = self.now();
            frame.success(Transform::Normal, None, now);
        } else {
            frame.fail(CaptureFailureReason::BufferConstraints);
        }
    }
}

impl ImageCaptureSourceHandler for State {}

impl OutputCaptureSourceHandler for State {
    fn output_capture_source_state(&mut self) -> &mut OutputCaptureSourceState {
        &mut self.proto.output_capture
    }
    fn output_source_created(&mut self, source: ImageCaptureSource, output: &Output) {
        source.user_data().insert_if_missing_threadsafe(|| What::Screen(output.downgrade()));
    }
}

impl ToplevelCaptureSourceHandler for State {
    fn toplevel_capture_source_state(&mut self) -> &mut ToplevelCaptureSourceState {
        &mut self.proto.toplevel_capture
    }
    fn toplevel_source_created(&mut self, source: ImageCaptureSource, toplevel: ForeignToplevelHandle) {
        if let Some(id) = self.windows.iter().find(|w| w.handle.matches(&toplevel)).map(|w| w.id) {
            source.user_data().insert_if_missing_threadsafe(|| What::Window(id));
        }
    }
}

impl ImageCopyCaptureHandler for State {
    fn image_copy_capture_state(&mut self) -> &mut ImageCopyCaptureState {
        &mut self.proto.copy_capture
    }

    fn capture_constraints(&mut self, source: &ImageCaptureSource) -> Option<BufferConstraints> {
        self.constraints(source.user_data().get::<What>()?)
    }

    fn new_session(&mut self, session: Session) {
        self.captures.sessions.push(session);
    }

    fn frame(&mut self, session: &SessionRef, frame: Frame) {
        // The first picture comes at once. Later ones wait until something changes.
        let first = session.user_data().insert_if_missing_threadsafe(|| Started);
        if first {
            self.give(session, frame);
        } else {
            self.captures.waiting.push((session.clone(), frame));
        }
    }

    fn session_destroyed(&mut self, session: SessionRef) {
        self.captures.sessions.retain(|s| *s != session);
        self.captures.waiting.retain(|(s, _)| *s != session);
    }
}

struct Started;
