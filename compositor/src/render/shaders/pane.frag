// SPDX-License-Identifier: GPL-3.0-or-later
// Glass in front of what lies behind it, already blurred: cut round, bent at its edge, tinted and lit.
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

// The same four as in clip.frag.
uniform vec4 part;
uniform vec2 shown;
uniform vec4 clip;
uniform vec4 radius;
// How far the edge bends, how much its colours part, the light on the edge, and grain. Each from 0 to 1.
uniform vec4 glass;
uniform vec4 tint;
// Brightness and contrast.
uniform vec2 tone;
// How round the corners are: 2 is a circle, more is flatter.
uniform float power;

float distance_to(vec2 p, vec2 half_size, vec4 r) {
    float side = p.x < 0.0 ? (p.y < 0.0 ? r.x : r.w) : (p.y < 0.0 ? r.y : r.z);
    vec2 q = abs(p) - half_size + side;
    vec2 o = max(q, 0.0);
    float far = power < 2.05 && power > 1.95 ? length(o) : pow(pow(o.x, power) + pow(o.y, power), 1.0 / power);
    return min(max(q.x, q.y), 0.0) + far - side;
}

float grain(vec2 p) {
    return fract(sin(dot(floor(p), vec2(12.9898, 78.233))) * 43758.5453) - 0.5;
}

vec3 behind(vec2 at) {
    vec2 inside = clamp(at, 0.002, 0.998);
    return texture2D(tex, part.xy + inside * part.zw).rgb;
}

void main() {
    vec2 uv = (v_coords - part.xy) / part.zw;
    vec2 p = uv * shown - clip.xy - clip.zw * 0.5;
    vec2 half_size = clip.zw * 0.5;
    float d = distance_to(p, half_size, radius);
    float inside = clamp(0.5 - d, 0.0, 1.0);

    // Towards the edge a thick pane bends what is behind it inwards, like a lens.
    float rim = min(min(half_size.x, half_size.y), 46.0);
    float bend = clamp(1.0 + d / rim, 0.0, 1.0);
    vec2 away = vec2(distance_to(p + vec2(1.0, 0.0), half_size, radius) - distance_to(p - vec2(1.0, 0.0), half_size, radius),
                     distance_to(p + vec2(0.0, 1.0), half_size, radius) - distance_to(p - vec2(0.0, 1.0), half_size, radius));
    vec2 way = length(away) > 0.001 ? normalize(away) : vec2(0.0);
    vec2 by = -way * bend * bend * bend * glass.x * rim * 1.4 / shown;
    vec3 c = behind(uv + by);
    if (glass.y > 0.001) {
        c.r = behind(uv + by * (1.0 + glass.y * 0.5)).r;
        c.b = behind(uv + by * (1.0 - glass.y * 0.5)).b;
    }
    c = (c - 0.5) * tone.y + 0.5;
    c *= tone.x;
    c = mix(c, tint.rgb, tint.a);
    c += grain(uv * shown) * glass.w * 0.5;
    // Light from above left, and a little from below right.
    float line = smoothstep(-1.8, -0.4, d) * inside;
    float lit = dot(way, normalize(vec2(-0.5, -0.86)));
    c += line * glass.z * (0.5 * max(lit, 0.0) + 0.2 * max(-lit, 0.0) + 0.08);
    gl_FragColor = vec4(clamp(c, 0.0, 1.0), 1.0) * alpha * inside;
}
