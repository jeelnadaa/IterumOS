// SPDX-License-Identifier: GPL-3.0-or-later
// The finished picture of a screen in other colours: warmer, or for people who see colours differently.
precision highp float;
uniform sampler2D tex;
uniform float alpha;
varying vec2 v_coords;

uniform vec3 red;
uniform vec3 green;
uniform vec3 blue;
uniform float add;

void main() {
    vec3 c = texture2D(tex, v_coords).rgb;
    c = vec3(dot(c, red), dot(c, green), dot(c, blue)) + add;
    gl_FragColor = vec4(clamp(c, 0.0, 1.0), 1.0) * alpha;
}
