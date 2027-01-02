# Coming from Hyprland

<!-- Made by: iterumctl import-hyprland --page. Change core/ctl/data/hyprland.txt instead. -->

Bring your config over with one command. It reads `hyprland.conf` and `hyprland.lua` (which it never runs), and lists what it couldn't convert:

```bash
iterumctl import-hyprland --try     # only look
iterumctl import-hyprland           # from ~/.config/hypr
```

This page lists every option of Hyprland 0.54.3 and 0.57.2. Of 410 options, **134 are the same here, 55 work in another way, 134 aren't needed, and 87 are missing**. Most of those missing are effects. Shortcuts, rules, screens, devices, animations and layouts are converted too.

## animations

| Hyprland | Here | |
|---|---|---|
| `enabled` | `animations.enabled` (Animations: Enabled) | the same |
| `workspace_wraparound` | `desktops.go-around` (Desktops: Go around) | the same |

## binds

| Hyprland | Here | |
|---|---|---|
| `allow_pin_fullscreen` | A window on all desktops can always be fullscreen | not needed |
| `allow_workspace_cycles` | `desktops.back-and-forth` (Desktops: Back and forth) | the same |
| `client_requested_fs_uses_layout_handler` | Only for layouts written as a plugin | not needed |
| `disable_keybind_grabbing` | window-rule allow-grabbing-keys #false, for one program or for all | another way |
| `drag_center_window` | A window being dragged keeps its distance to the pointer | **missing** |
| `drag_threshold` | Clicks and drags are told apart by themselves | not needed |
| `focus_preferred_method` | Moving the focus takes the window that is nearest | not needed |
| `hide_special_on_workspace_change` | `desktops.close-hidden` (Desktops: Close hidden) | the same |
| `ignore_group_lock` | The action lock-tabs | another way |
| `movefocus_cycles_fullscreen` | Fixed | **missing** |
| `movefocus_cycles_groupfirst` | The actions next-tab and previous-tab | another way |
| `pass_mouse_when_bound` | pass #true on a single shortcut | another way |
| `scroll_event_delay` | Fixed | **missing** |
| `window_direction_monitor_fallback` | Moving the focus past the edge goes to the next screen | not needed |
| `workspace_back_and_forth` | `desktops.back-and-forth` (Desktops: Back and forth) | the same |
| `workspace_center_on` | The focus returns to the window that was used last | not needed |

## cursor

| Hyprland | Here | |
|---|---|---|
| `default_monitor` | screens: main #true | another way |
| `enable_hyprcursor` | Pointers use the format all programs know | not needed |
| `hide_on_key_press` | `pointer.hide-while-typing` (Pointer: Hide while typing) | the same |
| `hide_on_tablet` | The pointer is only there while a mouse is used | not needed |
| `hide_on_touch` | The pointer is only there while a mouse is used | not needed |
| `hotspot_padding` | Not needed for what it does here | not needed |
| `inactive_timeout` | `pointer.hide-after` (Pointer: Hide after) | the same |
| `invisible` | pointer.hide-after 1 | another way |
| `min_refresh_rate` | Decided by the screen | not needed |
| `no_break_fs_vrr` | Decided by itself | not needed |
| `no_hardware_cursors` | Tried, and drawn when it doesn't work | not needed |
| `no_warps` | `pointer.follow-focus` (Pointer: Follow focus) | the same |
| `persistent_warps` | The pointer goes to the middle of the window | not needed |
| `sync_gsettings_theme` | Always | not needed |
| `use_cpu_buffer` | Decided by itself | not needed |
| `warp_back_after_non_mouse_input` | The pointer stays where it is | **missing** |
| `warp_on_change_workspace` | `pointer.follow-focus` (Pointer: Follow focus) | the same |
| `warp_on_monitor_change` | `pointer.follow-focus` (Pointer: Follow focus) | the same |
| `warp_on_toggle_special` | `pointer.follow-focus` (Pointer: Follow focus) | the same |
| `zoom_detached_camera` | The zoom always follows the pointer | **missing** |
| `zoom_disable_aa` | Always smooth | **missing** |
| `zoom_factor` | The action zoom, with pointer.zoom-step | another way |
| `zoom_rigid` | The zoom always follows the pointer | **missing** |

## debug

| Hyprland | Here | |
|---|---|---|
| `colored_stdout_logs` | For developers of Hyprland | not needed |
| `damage_blink` | For developers of Hyprland | not needed |
| `damage_tracking` | For developers of Hyprland | not needed |
| `disable_logs` | For developers of Hyprland | not needed |
| `disable_scale_checks` | For developers of Hyprland | not needed |
| `disable_time` | For developers of Hyprland | not needed |
| `ds_handle_same_buffer` | For developers of Hyprland | not needed |
| `ds_handle_same_buffer_fifo` | For developers of Hyprland | not needed |
| `enable_stdout_logs` | For developers of Hyprland | not needed |
| `error_limit` | "iterumctl check" lists all mistakes | not needed |
| `error_position` | Mistakes are shown in Settings and by "iterumctl check" | not needed |
| `fifo_pending_workaround` | For developers of Hyprland | not needed |
| `full_cm_proto` | For developers of Hyprland | not needed |
| `gl_debugging` | For developers of Hyprland | not needed |
| `invalidate_buffers` | For developers of Hyprland | not needed |
| `invalidate_fp16` | For developers of Hyprland | not needed |
| `log_damage` | For developers of Hyprland | not needed |
| `manual_crash` | For developers of Hyprland | not needed |
| `overlay` | "iterumctl speed" measures how fast it draws | not needed |
| `pass` | For developers of Hyprland | not needed |
| `render_solitary_wo_damage` | For developers of Hyprland | not needed |
| `suppress_errors` | For developers of Hyprland | not needed |
| `vfr` | Only what changes is drawn, always | not needed |

## decoration

| Hyprland | Here | |
|---|---|---|
| `active_opacity` | `windows.opacity-active` (Windows: Opacity, current window) | the same |
| `blur:acrylic:aberration` | `glass.fringes` (Glass: Fringes) | the same |
| `blur:acrylic:bulb` | `glass.edge-light` (Glass: Edge light) | the same |
| `blur:acrylic:clarity` | theme.opacity | another way |
| `blur:acrylic:refraction` | `glass.refraction` (Glass: Refraction) | the same |
| `blur:acrylic:tint` | The tint comes from the design and the wallpaper | not needed |
| `blur:aurora:color1` | No such effect | **missing** |
| `blur:aurora:color2` | No such effect | **missing** |
| `blur:aurora:intensity` | No such effect | **missing** |
| `blur:aurora:speed` | No such effect | **missing** |
| `blur:brightness` | Chosen so that text on glass can be read on any wallpaper | not needed |
| `blur:contrast` | Chosen so that text on glass can be read on any wallpaper | not needed |
| `blur:drops:speed` | No such effect | **missing** |
| `blur:enabled` | `windows.blur` (Windows: Blur) | the same |
| `blur:fluid_jar:color` | No such effect | **missing** |
| `blur:fluid_jar:distortion` | No such effect | **missing** |
| `blur:fluid_jar:fill_amount` | No such effect | **missing** |
| `blur:fluid_jar:mass` | No such effect | **missing** |
| `blur:fluid_jar:precision` | No such effect | **missing** |
| `blur:fluid_jar:speed` | No such effect | **missing** |
| `blur:fluid_jar:turbulence` | No such effect | **missing** |
| `blur:glass:refraction` | `glass.refraction` (Glass: Refraction) | the same |
| `blur:glass:roughness` | windows.blur-size | another way |
| `blur:glass:size` | Part of the design | **missing** |
| `blur:haze:intensity` | No such effect | **missing** |
| `blur:haze:iridescence` | No such effect | **missing** |
| `blur:heat_shimmer:speed` | No such effect | **missing** |
| `blur:ignore_opacity` | Glass is blurred the same whatever the opacity | not needed |
| `blur:input_methods` | No | **missing** |
| `blur:input_methods_ignorealpha` | No | **missing** |
| `blur:new_optimizations` | Always | not needed |
| `blur:noise` | `windows.blur-noise` (Windows: Blur noise) | the same |
| `blur:passes` | `windows.blur-passes` (Windows: Blur passes) | the same |
| `blur:popups` | Menus of programs have a solid background | **missing** |
| `blur:popups_ignorealpha` | Menus of programs have a solid background | **missing** |
| `blur:proportional` | Decided by itself | not needed |
| `blur:ripple:duration` | A ring runs from the pointer when a button is pressed, with a fixed length | **missing** |
| `blur:ripple:radius` | Fixed | **missing** |
| `blur:ripple:strength` | Fixed | **missing** |
| `blur:ripple:width` | Fixed | **missing** |
| `blur:size` | `windows.blur-size` (Windows: Blur size) | the same |
| `blur:special` | Always | not needed |
| `blur:variant` | theme.material: glass, flat or plain | another way |
| `blur:vibrancy` | `windows.blur-saturation` (Windows: Blur saturation) | the same |
| `blur:vibrancy_darkness` | Chosen so that text on glass can be read on any wallpaper | not needed |
| `blur:water:damping` | No such effect | **missing** |
| `blur:water:duration` | No such effect | **missing** |
| `blur:water:radius` | No such effect | **missing** |
| `blur:water:speed` | No such effect | **missing** |
| `blur:water:strength` | No such effect | **missing** |
| `blur:xray` | theme.effects: with less than all, windows blur only the wallpaper | another way |
| `border_part_of_window` | Fixed | **missing** |
| `dim_around` | window-rule dim-around | another way |
| `dim_inactive` | `windows.dim-inactive` (Windows: Dim inactive) | the same |
| `dim_modal` | `windows.dim-behind-dialog` (Windows: Dim behind dialog) | the same |
| `dim_special` | `tiling.hidden-desktop-dim` (Tiling: Hidden desktop dim) | the same |
| `dim_strength` | windows.dim-inactive is the strength | another way |
| `fullscreen_opacity` | `windows.opacity-fullscreen` (Windows: Opacity, fullscreen) | the same |
| `glow:color` | `windows.glow-color` (Windows: Glow colour) | the same |
| `glow:color_inactive` | `windows.glow-color-inactive` (Windows: Glow colour, other windows) | the same |
| `glow:enabled` | windows.glow above 0 | another way |
| `glow:range` | `windows.glow` (Windows: Glow) | the same |
| `glow:render_power` | windows.shadow-falloff | another way |
| `inactive_opacity` | `windows.opacity-inactive` (Windows: Opacity, other windows) | the same |
| `motion_blur:enabled` | No such effect | **missing** |
| `motion_blur:samples` | No such effect | **missing** |
| `rounding` | `windows.corner-radius` (Windows: Corner radius) | the same |
| `rounding_power` | `windows.corner-shape` (Windows: Corner shape) | the same |
| `screen_shader` | Own shaders aren't possible: they could show something wrong on the lock screen | **missing** |
| `shadow:color` | `windows.shadow-color` (Windows: Shadow colour) | the same |
| `shadow:color_inactive` | `windows.shadow-color-inactive` (Windows: Shadow colour, other windows) | the same |
| `shadow:enabled` | `windows.shadow` (Windows: Shadow) | the same |
| `shadow:ignore_window` | Nothing of the shadow is drawn below the window | not needed |
| `shadow:offset` | windows.shadow-x and windows.shadow-y | another way |
| `shadow:range` | `windows.shadow-size` (Windows: Shadow size) | the same |
| `shadow:render_power` | windows.shadow-falloff | another way |
| `shadow:scale` | `windows.shadow-scale` (Windows: Shadow scale) | the same |
| `shadow:sharp` | `windows.shadow-hard` (Windows: Hard shadow) | the same |
| `wobble:damping` | `animations.wobble-damping` (Animations: Wobble damping) | the same |
| `wobble:enabled` | `animations.wobble` (Animations: Wobble) | the same |
| `wobble:intensity` | `animations.wobble-strength` (Animations: Wobble strength) | the same |
| `wobble:mass` | The stiffness says the same | not needed |
| `wobble:mesh` | Sixteen points, always | not needed |
| `wobble:stiffness` | `animations.wobble-stiffness` (Animations: Wobble stiffness) | the same |
| `wobble:value_epsilon` | Decided by itself | not needed |
| `wobble:velocity_epsilon` | Decided by itself | not needed |

## dwindle

| Hyprland | Here | |
|---|---|---|
| `default_split_ratio` | `dwindle.split` (Dwindle layout: Split) | the same |
| `force_split` | `dwindle.new-window` (Dwindle layout: New window) | the same |
| `permanent_direction_override` | `dwindle.keep-next` (Dwindle layout: Keep next) | the same |
| `precise_mouse_move` | A window is dropped on the half the pointer is over | **missing** |
| `preserve_split` | `dwindle.keep-direction` (Dwindle layout: Keep direction) | the same |
| `pseudotile` | A tiled window always fills its place | **missing** |
| `smart_resizing` | Fixed | **missing** |
| `smart_split` | dwindle.new-window pointer | another way |
| `special_scale_factor` | `tiling.hidden-desktop-size` (Tiling: Hidden desktop size) | the same |
| `split_bias` | `dwindle.split-for` (Dwindle layout: Split for) | the same |
| `split_width_multiplier` | `dwindle.width-factor` (Dwindle layout: Width factor) | the same |
| `use_active_for_splits` | `dwindle.splits` (Dwindle layout: Makes room) | the same |

## ecosystem

| Hyprland | Here | |
|---|---|---|
| `enforce_permissions` | Sandboxed programs have to ask before they see the screen or the clipboard; others don't | another way |
| `no_donation_nag` | There is none | not needed |
| `no_update_news` | There are none | not needed |

## experimental

| Hyprland | Here | |
|---|---|---|
| `wp_cm_1_2` | For developers of Hyprland | not needed |

## general

| Hyprland | Here | |
|---|---|---|
| `allow_tearing` | Every picture is shown whole. Our drawing library can't do it the other way yet | **missing** |
| `border_size` | `windows.border-width` (Windows: Border width) | the same |
| `col.active_border` | `windows.border-active` (Windows: Border, current window) | the same |
| `col.inactive_border` | `windows.border-inactive` (Windows: Border, other windows) | the same |
| `col.nogroup_border` | The same border as other windows | **missing** |
| `col.nogroup_border_active` | The same border as other windows | **missing** |
| `extend_border_grab_area` | `windows.resize-area` (Windows: Resize area) | the same |
| `float_gaps` | Floating windows stay where they are put | not needed |
| `gaps_in` | `windows.gap-inner` (Windows: Gap between windows) | the same |
| `gaps_out` | `windows.gap-outer` (Windows: Gap around windows) | the same |
| `gaps_workspaces` | `desktops.gap` (Desktops: Gap) | the same |
| `hover_icon_on_border` | Always | not needed |
| `layout` | `tiling.layout` (Tiling: Layout) | the same |
| `locale` | "iter language", for the whole system | another way |
| `modal_parent_blocking` | Programs do this themselves | not needed |
| `no_focus_fallback` | Moving the focus stops at the last window | not needed |
| `resize_corner` | The nearest corner | **missing** |
| `resize_on_border` | `windows.resize-on-border` (Windows: Resize on border) | the same |
| `snap:border_overlap` | Edges lie side by side | not needed |
| `snap:enabled` | `snapping.enabled` (Snapping: Snap to the edges) | the same |
| `snap:monitor_gap` | `snapping.distance` (Snapping: Distance) | the same |
| `snap:respect_gaps` | snapping.gap | another way |
| `snap:window_gap` | `snapping.distance` (Snapping: Distance) | the same |

## gestures

| Hyprland | Here | |
|---|---|---|
| `close_max_timeout` | Decided by itself | not needed |
| `scrolling:move_snap_cursor` | No | **missing** |
| `scrolling:move_snap_to_grid` | No | **missing** |
| `workspace_swipe_cancel_ratio` | `touchpad.swipe-share` (Touchpad: Swipe share) | the same |
| `workspace_swipe_create_new` | `desktops.automatic` (Desktops: Automatic) | the same |
| `workspace_swipe_direction_lock` | Always | not needed |
| `workspace_swipe_direction_lock_threshold` | `touchpad.swipe-begins` (Touchpad: Swipe begins) | the same |
| `workspace_swipe_distance` | `touchpad.swipe-distance` (Touchpad: Swipe distance) | the same |
| `workspace_swipe_forever` | One desktop for each swipe | **missing** |
| `workspace_swipe_invert` | gesture with the other direction | another way |
| `workspace_swipe_min_speed_to_force` | `touchpad.swipe-speed` (Touchpad: Swipe speed) | the same |
| `workspace_swipe_touch` | Gestures on a touch screen | **missing** |
| `workspace_swipe_touch_invert` | Gestures on a touch screen | **missing** |
| `workspace_swipe_use_r` | Desktops belong to all screens | not needed |

## group

| Hyprland | Here | |
|---|---|---|
| `auto_group` | `tabs.join-new` (Tabs: Join new) | the same |
| `col.border_active` | windows.border-active, as for all windows | another way |
| `col.border_inactive` | windows.border-inactive, as for all windows | another way |
| `col.border_locked_active` | tabs.locked shows it on the tabs | another way |
| `col.border_locked_inactive` | tabs.locked shows it on the tabs | another way |
| `drag_into_group` | `tabs.drop` (Tabs: Drop) | the same |
| `focus_removed_window` | `tabs.focus-taken-out` (Tabs: Focus taken out) | the same |
| `group_on_movetoworkspace` | tabs.join-new | another way |
| `groupbar:blur` | As the design has it | not needed |
| `groupbar:col.active` | `tabs.active` (Tabs: Active) | the same |
| `groupbar:col.inactive` | `tabs.inactive` (Tabs: Inactive) | the same |
| `groupbar:col.locked_active` | `tabs.locked` (Tabs: Locked) | the same |
| `groupbar:col.locked_inactive` | `tabs.locked` (Tabs: Locked) | the same |
| `groupbar:disable_when_only` | A single window has no tabs | not needed |
| `groupbar:enabled` | Tabs are always shown | **missing** |
| `groupbar:font_family` | `theme.font` (Theme: Font) | the same |
| `groupbar:font_size` | theme.font-size | another way |
| `groupbar:font_weight_active` | As the design has it | not needed |
| `groupbar:font_weight_inactive` | As the design has it | not needed |
| `groupbar:gaps_in` | `tabs.gap` (Tabs: Gap) | the same |
| `groupbar:gaps_out` | `tabs.gap-below` (Tabs: Gap below) | the same |
| `groupbar:gradient_round_only_edges` | As the design has it | **missing** |
| `groupbar:gradient_rounding` | As the design has it | **missing** |
| `groupbar:gradient_rounding_power` | As the design has it | **missing** |
| `groupbar:gradients` | One colour | **missing** |
| `groupbar:height` | `tabs.height` (Tabs: Height) | the same |
| `groupbar:indicator_gap` | No line below tabs | **missing** |
| `groupbar:indicator_height` | `tabs.line` (Tabs: Line) | the same |
| `groupbar:keep_upper_gap` | Decided by itself | not needed |
| `groupbar:middle_click_close` | `tabs.middle-click-close` (Tabs: Middle click close) | the same |
| `groupbar:priority` | Decided by itself | not needed |
| `groupbar:render_titles` | `tabs.titles` (Tabs: Titles) | the same |
| `groupbar:round_only_edges` | As the design has it | **missing** |
| `groupbar:rounding` | `tabs.radius` (Tabs: Radius) | the same |
| `groupbar:rounding_power` | As the design has it | **missing** |
| `groupbar:scrolling` | Always | not needed |
| `groupbar:stacked` | Side by side | **missing** |
| `groupbar:text_color` | `tabs.text-active` (Tabs: Text active) | the same |
| `groupbar:text_color_inactive` | `tabs.text-inactive` (Tabs: Text inactive) | the same |
| `groupbar:text_color_locked_active` | tabs.text-active | another way |
| `groupbar:text_color_locked_inactive` | tabs.text-inactive | another way |
| `groupbar:text_offset` | In the middle | not needed |
| `groupbar:text_padding` | As the design has it | not needed |
| `insert_after_current` | `tabs.place` (Tabs: Place) | the same |
| `merge_floated_into_tiled_on_groupbar` | tabs.drop | another way |
| `merge_groups_on_drag` | tabs.drop | another way |
| `merge_groups_on_groupbar` | tabs.drop | another way |

## input

| Hyprland | Here | |
|---|---|---|
| `accel_profile` | `mouse.acceleration` (Mouse: Acceleration) | the same |
| `emulate_discrete_scroll` | Decided by itself | not needed |
| `float_switch_override_focus` | Decided by itself | not needed |
| `focus_on_close` | The window used before gets the focus | not needed |
| `follow_mouse` | `windows.focus` (Windows: Focus follows) | the same |
| `follow_mouse_shrink` | No | **missing** |
| `follow_mouse_threshold` | `windows.focus-distance` (Windows: Focus distance) | the same |
| `force_no_accel` | `mouse.acceleration` (Mouse: Acceleration) | the same |
| `kb_file` | keyboard.layout, with a layout of your own in ~/.config/xkb | another way |
| `kb_layout` | `keyboard.layout` (Keyboard: Layout) | the same |
| `kb_model` | Not needed for keyboards of today | not needed |
| `kb_options` | `keyboard.options` (Keyboard: Options) | the same |
| `kb_rules` | Not needed for keyboards of today | not needed |
| `kb_variant` | `keyboard.variant` (Keyboard: Variant) | the same |
| `left_handed` | `mouse.left-handed` (Mouse: Left handed) | the same |
| `mouse_refocus` | Decided by itself | not needed |
| `natural_scroll` | `mouse.natural-scroll` (Mouse: Natural scroll) | the same |
| `numlock_by_default` | `keyboard.num-lock` (Keyboard: Num lock) | the same |
| `off_window_axis_events` | Scrolling goes to the window below the pointer | not needed |
| `repeat_delay` | `keyboard.repeat-delay` (Keyboard: Repeat delay) | the same |
| `repeat_rate` | `keyboard.repeat-rate` (Keyboard: Repeat rate) | the same |
| `resolve_binds_by_sym` | Shortcuts work by the letter on the key | not needed |
| `rotation` | `mouse.rotation` (Mouse: Rotation) | the same |
| `scroll_button` | mouse.scroll-button, by its name | another way |
| `scroll_button_lock` | `mouse.scroll-button-lock` (Mouse: Scroll button lock) | the same |
| `scroll_factor` | `mouse.scroll-speed` (Mouse: Scroll speed) | the same |
| `scroll_method` | touchpad.scroll | another way |
| `scroll_points` | An own curve for scrolling | **missing** |
| `sensitivity` | `mouse.speed` (Mouse: Speed) | the same |
| `special_fallthrough` | A hidden desktop has the focus while it is there | not needed |
| `swallow_focus_click` | `windows.click-counts` (Windows: Click counts) | the same |
| `tablet:absolute_region_position` | device screen-area, in percent | another way |
| `tablet:active_area_position` | device tablet-area, in percent | another way |
| `tablet:active_area_size` | device tablet-area, in percent | another way |
| `tablet:enabled` | device enabled #false | another way |
| `tablet:left_handed` | device left-handed | another way |
| `tablet:output` | device screen | another way |
| `tablet:region_position` | device screen-area, in percent | another way |
| `tablet:region_size` | device screen-area, in percent | another way |
| `tablet:relative_input` | device like-mouse | another way |
| `tablet:transform` | device turn | another way |
| `tablettool:eraser_button_mode` | No | **missing** |
| `tablettool:eraser_button_override` | No | **missing** |
| `tablettool:pressure_range_max` | device heaviest | another way |
| `tablettool:pressure_range_min` | device lightest | another way |
| `touchdevice:enabled` | device enabled #false | another way |
| `touchdevice:output` | device screen | another way |
| `touchdevice:transform` | It turns with the screen | not needed |
| `touchpad:clickfinger_behavior` | `touchpad.click` (Touchpad: Click) | the same |
| `touchpad:disable_while_typing` | `touchpad.off-while-typing` (Touchpad: Off while typing) | the same |
| `touchpad:drag_3fg` | gesture | another way |
| `touchpad:drag_lock` | touchpad.drag-lock #true | another way |
| `touchpad:flip_x` | `touchpad.flip-x` (Touchpad: Mirror left and right) | the same |
| `touchpad:flip_y` | `touchpad.flip-y` (Touchpad: Mirror up and down) | the same |
| `touchpad:middle_button_emulation` | Both buttons, or three fingers | not needed |
| `touchpad:natural_scroll` | `touchpad.natural-scroll` (Touchpad: Natural scroll) | the same |
| `touchpad:scroll_factor` | `touchpad.scroll-speed` (Touchpad: Scroll speed) | the same |
| `touchpad:tap-and-drag` | `touchpad.tap-and-drag` (Touchpad: Tap and drag) | the same |
| `touchpad:tap-to-click` | `touchpad.tap-to-click` (Touchpad: Tap to click) | the same |
| `touchpad:tap_button_map` | `touchpad.tap-buttons` (Touchpad: Tap buttons) | the same |
| `virtualkeyboard:release_pressed_on_close` | Always | not needed |
| `virtualkeyboard:share_states` | Decided by itself | not needed |

## layers

| Hyprland | Here | |
|---|---|---|
| `allow_new_top_layers_over_existing_fullscreen` | Decided by itself | not needed |
| `layers_hog_keyboard_focus` | Decided by itself | not needed |

## layout

| Hyprland | Here | |
|---|---|---|
| `single_window_aspect_ratio` | `tiling.single-aspect` (Tiling: Single aspect) | the same |
| `single_window_aspect_ratio_tolerance` | Not needed for what it does here | not needed |

## master

| Hyprland | Here | |
|---|---|---|
| `allow_small_split` | `master.main-beside` (Main window layout: Main beside) | the same |
| `always_keep_position` | `master.keep-when-alone` (Main window layout: Keep when alone) | the same |
| `center_ignores_reserved` | The bar always keeps its place | not needed |
| `center_master_fallback` | `master.center-otherwise` (Main window layout: Center otherwise) | the same |
| `drop_at_cursor` | Fixed | **missing** |
| `focus_master_on_close` | `master.focus-main-on-close` (Main window layout: Focus main on close) | the same |
| `mfact` | `master.size` (Main window layout: Size) | the same |
| `new_on_active` | master.new-window after-current | another way |
| `new_on_top` | `master.new-window` (Main window layout: New window) | the same |
| `new_status` | `master.new-window` (Main window layout: New window) | the same |
| `orientation` | `master.main` (Main window layout: Main) | the same |
| `slave_count_for_center_master` | `master.center-from` (Main window layout: Center from) | the same |
| `smart_resizing` | Fixed | **missing** |
| `special_scale_factor` | `tiling.hidden-desktop-size` (Tiling: Hidden desktop size) | the same |

## misc

| Hyprland | Here | |
|---|---|---|
| `allow_session_lock_restore` | Always: when the lock screen crashes, a new one starts and the PC stays locked | not needed |
| `always_follow_on_dnd` | Decided by itself | not needed |
| `animate_manual_resizes` | Resizing follows the hand | **missing** |
| `animate_mouse_windowdragging` | Moving follows the hand | **missing** |
| `anr_missed_pings` | Decided by itself | not needed |
| `background_color` | `wallpaper.color` (Wallpaper: Color) | the same |
| `bell_sound` | Programs make no sound this way | **missing** |
| `close_special_on_empty` | Always | not needed |
| `col.splash` | There are no jokes on the wallpaper | not needed |
| `disable_autoreload` | Changes count when a file is saved | not needed |
| `disable_hyprland_guiutils_check` | Everything it needs is built in | not needed |
| `disable_hyprland_logo` | The wallpaper is part of the design | not needed |
| `disable_scale_notification` | There is none | not needed |
| `disable_splash_rendering` | There are no jokes on the wallpaper | not needed |
| `disable_watchdog_warning` | There is none | not needed |
| `disable_xdg_env_checks` | Decided by itself | not needed |
| `enable_anr_dialog` | Task Manager ends a program that hangs | not needed |
| `enable_swallow` | `windows.swallow-terminals` (Windows: Swallow terminals) | the same |
| `exit_window_retains_fullscreen` | No | **missing** |
| `float_force_onscreen` | Always: a part of the title bar can be reached | not needed |
| `focus_on_activate` | `windows.allow-focus-stealing` (Windows: Allow focus stealing) | the same |
| `font_family` | `theme.font` (Theme: Font) | the same |
| `force_default_wallpaper` | The wallpaper is part of the design | not needed |
| `initial_workspace_token_timeout` | A window opens on the desktop that is shown | **missing** |
| `initial_workspace_tracking` | A window opens on the desktop that is shown | **missing** |
| `key_press_enables_dpms` | Always | not needed |
| `layers_hog_keyboard_focus` | Decided by itself | not needed |
| `lockdead_screen_delay` | A new lock screen starts at once | not needed |
| `middle_click_paste` | `mouse.middle-click-paste` (Mouse: Middle click paste) | the same |
| `mouse_move_enables_dpms` | Always | not needed |
| `mouse_move_focuses_monitor` | Always | not needed |
| `name_vk_after_proc` | Not needed for what it does here | not needed |
| `new_float_force_onscreen` | Always | not needed |
| `on_focus_under_fullscreen` | Fixed | **missing** |
| `render_unfocused_fps` | One picture each second for windows nobody sees | not needed |
| `screencopy_force_8b` | Always | not needed |
| `session_lock_blur` | lock-screen.dim | another way |
| `session_lock_xray` | Nothing behind the lock screen is shown | not needed |
| `size_limits_tiled` | Only floating windows keep their smallest and largest size | **missing** |
| `splash_font_family` | There are no jokes on the wallpaper | not needed |
| `swallow_exception_regex` | For all programs or none | **missing** |
| `swallow_regex` | All terminals are known | not needed |
| `vfr` | Only what changes is drawn, always | not needed |
| `vrr` | screens: variable-refresh | another way |

## opengl

| Hyprland | Here | |
|---|---|---|
| `nvidia_anti_flicker` | Decided by itself | not needed |

## quirks

| Hyprland | Here | |
|---|---|---|
| `prefer_hdr` | HDR | **missing** |
| `skip_non_kms_dmabuf_formats` | Decided by itself | not needed |

## render

| Hyprland | Here | |
|---|---|---|
| `async_commit` | Decided by itself | not needed |
| `cm_auto_hdr` | HDR | **missing** |
| `cm_enabled` | Colour profiles for screens | **missing** |
| `cm_fs_passthrough` | HDR | **missing** |
| `cm_sdr_eotf` | HDR | **missing** |
| `commit_timing_enabled` | Decided by itself | not needed |
| `ctm_animation` | Colours change at once | **missing** |
| `direct_scanout` | Always, when it is possible | not needed |
| `expand_undersized_textures` | Decided by itself | not needed |
| `fp16_sdr_tf` | HDR | **missing** |
| `icc_vcgt_enabled` | Colour profiles for screens | **missing** |
| `keep_unmodified_copy` | Decided by itself | not needed |
| `new_render_scheduling` | Decided by itself | not needed |
| `non_shader_cm` | Colour profiles for screens | **missing** |
| `non_shader_cm_interop` | Colour profiles for screens | **missing** |
| `not_shown_fifo_lock` | Decided by itself | not needed |
| `send_content_type` | Decided by itself | not needed |
| `use_fp16` | HDR | **missing** |
| `use_shader_blur_blend` | Decided by itself | not needed |
| `xp_mode` | Only what can be seen is drawn | not needed |

## scrolling

| Hyprland | Here | |
|---|---|---|
| `column_width` | `scrolling.column-width` (Scrolling layout: Column width) | the same |
| `direction` | `scrolling.direction` (Scrolling layout: Direction) | the same |
| `explicit_column_widths` | `scrolling.widths` (Scrolling layout: Widths) | the same |
| `focus_fit_method` | `scrolling.follow` (Scrolling layout: Follow) | the same |
| `follow_focus` | Always | not needed |
| `follow_min_visible` | `scrolling.min-visible` (Scrolling layout: Min visible) | the same |
| `fullscreen_on_one_column` | `scrolling.fill-single` (Scrolling layout: Fill single) | the same |
| `wrap_focus` | `scrolling.wrap-focus` (Scrolling layout: Wrap focus) | the same |
| `wrap_swapcol` | `scrolling.wrap-columns` (Scrolling layout: Wrap columns) | the same |

## xwayland

| Hyprland | Here | |
|---|---|---|
| `create_abstract_socket` | Decided by itself | not needed |
| `enabled` | Started when an older program needs it | not needed |
| `force_zero_scaling` | Older programs get the full resolution | not needed |
| `use_nearest_neighbor` | Always smooth | not needed |
