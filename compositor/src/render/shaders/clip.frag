// SPDX-License-Identifier: GPL-3.0-or-later
// Draws a picture cut to a rounded rectangle.
//_DEFINES_

#if defined(EXTERNAL)
#extension GL_OES_EGL_image_external : require
#endif

precision highp float;
#if defined(EXTERNAL)
uniform samplerExternalOES tex;
#else
uniform sampler2D tex;
#endif

uniform float alpha;
varying vec2 v_coords;

// The part of the texture that is used: x, y, width, height from 0 to 1.
uniform vec4 part;
// Size of the drawn picture, and the rounded rectangle inside it, in pixels.
uniform vec2 shown;
uniform vec4 clip;
// Top left, top right, bottom right, bottom left.
uniform vec4 radius;
uniform float power;

float distance_to(vec2 p, vec2 half_size, vec4 r) {
    float side = p.x < 0.0 ? (p.y < 0.0 ? r.x : r.w) : (p.y < 0.0 ? r.y : r.z);
    vec2 q = abs(p) - half_size + side;
    vec2 o = max(q, 0.0);
    // 2 is a part of a circle, more flows into the sides.
    float far = power < 2.05 && power > 1.95 ? length(o) : pow(pow(o.x, power) + pow(o.y, power), 1.0 / power);
    return min(max(q.x, q.y), 0.0) + far - side;
}

void main() {
    vec4 color = texture2D(tex, v_coords);
#if defined(NO_ALPHA)
    color = vec4(color.rgb, 1.0);
#endif
    vec2 at = (v_coords - part.xy) / part.zw * shown - clip.xy - clip.zw * 0.5;
    gl_FragColor = color * alpha * clamp(0.5 - distance_to(at, clip.zw * 0.5, radius), 0.0, 1.0);
}
