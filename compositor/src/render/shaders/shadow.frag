// SPDX-License-Identifier: GPL-3.0-or-later
// A soft shadow around a rounded rectangle, with a hole where the window is, so
// that it doesn't darken a see-through window.
precision highp float;
varying vec2 v_coords;
uniform vec2 size;
uniform float alpha;

uniform vec4 color;
uniform float blur;
uniform float radius;
// The shape that throws the shadow, and the window itself: x, y, width, height.
uniform vec4 shape;
uniform vec4 hole;

float distance_to(vec2 p, vec4 r, float round) {
    vec2 q = abs(p - r.xy - r.zw * 0.5) - r.zw * 0.5 + round;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - round;
}

void main() {
    vec2 p = v_coords * size;
    float t = clamp(0.5 - distance_to(p, shape, radius) / (2.0 * blur), 0.0, 1.0);
    // Close to a real blur, and much cheaper.
    float strength = t * t * (3.0 - 2.0 * t);
    float outside = clamp(distance_to(p, hole, radius) + 0.5, 0.0, 1.0);
    gl_FragColor = color * strength * outside * alpha;
}
