// SPDX-License-Identifier: GPL-3.0-or-later
// A soft shadow around a rounded rectangle, with a hole where the window is, so
// that it doesn't darken a see-through window.
precision highp float;
varying vec2 v_coords;
uniform vec2 size;
uniform float alpha;

uniform vec4 color;
uniform float blur;
// How quickly it fades, and whether its edge is hard.
uniform float fall;
uniform float hard;
uniform float radius;
uniform float power;
// The shape that throws the shadow, and the window itself: x, y, width, height.
uniform vec4 shape;
uniform vec4 hole;

float distance_to(vec2 p, vec4 r, float round) {
    vec2 q = abs(p - r.xy - r.zw * 0.5) - r.zw * 0.5 + round;
    vec2 o = max(q, 0.0);
    // 2 is a part of a circle, more flows into the sides.
    float far = power < 2.05 && power > 1.95 ? length(o) : pow(pow(o.x, power) + pow(o.y, power), 1.0 / power);
    return min(max(q.x, q.y), 0.0) + far - round;
}

void main() {
    vec2 p = v_coords * size;
    float t = clamp(0.5 - distance_to(p, shape, radius) / (2.0 * blur), 0.0, 1.0);
    // Close to a real blur, and much cheaper.
    float strength = pow(t * t * (3.0 - 2.0 * t), fall);
    if (hard > 0.5)
        strength = clamp(0.5 - distance_to(p, shape, radius), 0.0, 1.0);
    float outside = clamp(distance_to(p, hole, radius) + 0.5, 0.0, 1.0);
    gl_FragColor = color * strength * outside * alpha;
}
