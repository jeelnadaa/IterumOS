// SPDX-License-Identifier: GPL-3.0-or-later
// The old look, with holes through which the new one shows. The holes grow until nothing is left.
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;

// 0 fades, 1 slanted panes, 2 a drop, 3 the repeat sign.
uniform float kind;
// How far along, from 0 to 1.
uniform float share;
// Size of the screen, and where the drop falls, in pixels.
uniform vec2 screen;
uniform vec2 at;

float soft(float d) {
    return clamp(0.5 - d, 0.0, 1.0);
}

// Inside a pane that is open from `a` to `b`.
float pane(float x, float a, float b, float width) {
    float open = a + (b - a) * share;
    return step(a, x) * soft((x - open) * width);
}

void main() {
    vec2 p = v_coords * screen;
    float hole = 0.0;
    vec3 light = vec3(0.0);
    vec2 from = v_coords;
    if (kind < 0.5) {
        hole = share;
    } else if (kind < 1.5) {
        float lean = screen.y * 0.42;
        float width = screen.x + lean;
        float x = (p.x + p.y * 0.42) / width;
        hole = pane(x, 0.0, 0.13, width) + pane(x, 0.13, 0.2, width) + pane(x, 0.2, 0.42, width) + pane(x, 0.42, 0.5, width)
             + pane(x, 0.5, 0.71, width) + pane(x, 0.71, 0.78, width) + pane(x, 0.78, 1.0, width);
    } else if (kind < 2.5) {
        float reach = length(max(at, screen - at)) + 40.0;
        float d = length(p - at) - reach * share;
        hole = soft(d);
        // The edge of the drop bends what lies behind it and catches the light.
        float rim = clamp(1.0 - d / 28.0, 0.0, 1.0) * (1.0 - hole);
        from -= normalize(p - at + 0.001) * rim * rim * 22.0 / screen;
        light = vec3(0.28 * rim * rim);
    } else {
        // A thin bar runs ahead, the thick one brings the new look.
        float thin = screen.x * 0.018;
        float gap = screen.x * 0.03;
        float x = share < 0.34 ? mix(-gap - thin, screen.x * 0.16, share / 0.34)
                : share < 0.48 ? mix(screen.x * 0.16, screen.x * 0.2, (share - 0.34) / 0.14)
                : mix(screen.x * 0.2, screen.x + 2.0, (share - 0.48) / 0.52);
        hole = max(soft(p.x - x), soft(p.x - x - gap - thin) * soft(x + gap - p.x));
        from.x -= 0.05 * share;
    }
    vec4 old = texture2D(tex, clamp(from, 0.0, 1.0));
    gl_FragColor = vec4(old.rgb + light, 1.0) * (1.0 - clamp(hole, 0.0, 1.0)) * alpha;
}
