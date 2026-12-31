// SPDX-License-Identifier: GPL-3.0-or-later
// Light on a pane of glass: brightest under the pointer, with a shine along the edges.
precision highp float;
varying vec2 v_coords;
uniform vec2 size;
uniform float alpha;

// Where the pointer is on the pane, and how far its light reaches, in pixels.
uniform vec2 at;
uniform float reach;
uniform float radius;

float distance_to(vec2 p, vec2 half_size, float r) {
    vec2 q = abs(p) - half_size + r;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
    vec2 p = v_coords * size;
    float d = distance_to(p - size * 0.5, size * 0.5, radius);
    float inside = clamp(0.5 - d, 0.0, 1.0);
    float spot = 0.2 * (1.0 - smoothstep(0.0, 0.65, length(p - at) / reach));
    float edge = 0.18 * smoothstep(reach * 0.06, 0.0, -d);
    gl_FragColor = vec4(min(spot + edge, 1.0) * inside * alpha);
}
