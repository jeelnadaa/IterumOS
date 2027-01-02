// SPDX-License-Identifier: GPL-3.0-or-later
// One direction of the blur behind glass. The second pass also gives the colours their strength.
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;

// One step along the blur, in shares of the texture.
uniform vec2 step_by;
// 0 for the first pass. Then 1 with dark colours and 2 with light ones.
uniform float finish;
uniform float saturation;

void main() {
    vec4 sum = vec4(0.0);
    float all = 0.0;
    for (int i = -9; i <= 9; i++) {
        float x = float(i);
        float w = exp(-x * x / 32.0);
        sum += texture2D(tex, clamp(v_coords + step_by * x, 0.001, 0.999)) * w;
        all += w;
    }
    vec3 c = (sum / all).rgb;
    if (finish > 0.5) {
        float grey = dot(c, vec3(0.2126, 0.7152, 0.0722));
        c = clamp(mix(vec3(grey), c, saturation) * 1.06, 0.0, 1.0);
        // Only what would make text hard to read is held back: very bright behind light text, very dark behind dark text.
        float now = dot(c, vec3(0.2126, 0.7152, 0.0722));
        if (finish < 1.5)
            c *= 0.62 / max(now, 0.62);
        else
            c = 1.0 - (1.0 - c) * (0.62 / max(1.0 - now, 0.62));
    }
    gl_FragColor = vec4(c, 1.0) * alpha;
}
