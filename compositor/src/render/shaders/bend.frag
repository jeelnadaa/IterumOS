// SPDX-License-Identifier: GPL-3.0-or-later
// A window that sways. Sixteen points are out of their place, and everything between them follows smoothly.
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;

// Where the window is in this picture: left, top, width and height, as shares of it.
uniform vec4 inner;
// How far each point is out of its place, as shares of the picture. Four rows of four.
uniform mat4 across;
uniform mat4 down;

vec4 weights(float t) {
    float u = 1.0 - t;
    return vec4(u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
}

vec2 moved(vec2 at) {
    vec2 q = clamp((at - inner.xy) / inner.zw, 0.0, 1.0);
    vec4 x = weights(q.x);
    vec4 y = weights(q.y);
    return vec2(dot(y, across * x), dot(y, down * x));
}

void main() {
    // What is shown here was somewhere else. That place isn't known, but guessing again from each guess soon finds it.
    vec2 from = v_coords;
    for (int i = 0; i < 4; i++) {
        from = v_coords - moved(from);
    }
    vec2 inside = step(vec2(0.0), from) * step(from, vec2(1.0));
    gl_FragColor = texture2D(tex, clamp(from, 0.0, 1.0)) * inside.x * inside.y * alpha;
}
