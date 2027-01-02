// SPDX-License-Identifier: GPL-3.0-or-later
// A window's border and title bar. The place of the program's picture stays empty.
precision highp float;
varying vec2 v_coords;
uniform vec2 size;
uniform float alpha;

uniform float radius;
uniform float power;
uniform float border;
uniform float head;
uniform vec4 head_color;
uniform vec4 color_a;
uniform vec4 color_b;
uniform vec4 color_c;
uniform vec4 color_d;
uniform float colors;
uniform float angle;

float distance_to(vec2 p, vec2 half_size, float r) {
    vec2 q = abs(p) - half_size + r;
    vec2 o = max(q, 0.0);
    // 2 is a part of a circle, more flows into the sides.
    float far = power < 2.05 && power > 1.95 ? length(o) : pow(pow(o.x, power) + pow(o.y, power), 1.0 / power);
    return min(max(q.x, q.y), 0.0) + far - r;
}

vec4 gradient(vec2 p) {
    if (colors < 1.5)
        return color_a;
    vec2 way = vec2(cos(angle), sin(angle));
    float reach = dot(abs(way), size * 0.5);
    float t = clamp(dot(p, way) / reach * 0.5 + 0.5, 0.0, 1.0) * (colors - 1.0);
    if (t < 1.0)
        return mix(color_a, color_b, t);
    if (t < 2.0)
        return mix(color_b, color_c, t - 1.0);
    return mix(color_c, color_d, t - 2.0);
}

void main() {
    vec2 at = v_coords * size;
    vec2 p = at - size * 0.5;
    float outer = clamp(0.5 - distance_to(p, size * 0.5, radius), 0.0, 1.0);
    float inner = clamp(0.5 - distance_to(p, size * 0.5 - border, max(radius - border, 0.0)), 0.0, 1.0);
    float in_head = at.y < border + head ? 1.0 : 0.0;
    vec4 color = gradient(p) * (outer - min(inner, outer)) + head_color * inner * in_head;
    gl_FragColor = color * alpha;
}
