#version 300 es
precision highp float;
precision highp int;
// Backdrop: three cloth ribbons in the current flag's colours. It is a pure
// function of position and blur, so glass can refract and frost it directly
// without rendering to an offscreen buffer first.
uniform vec2 u_res;
uniform vec3 u_pal[3];
uniform float u_phase;
uniform float u_dark;

vec3 ribbon(vec3 under, float w, float at, float half_w, vec3 col, float blur) {
    float d = (w - at) / half_w;
    float cover = 1.0 - smoothstep(-blur, blur, abs(w - at) - half_w);
    float fold = 0.5 + 0.5 * sin(d * 2.4 + 0.9);
    vec3 lit = mix(col * 0.80, mix(col, vec3(1.0), 0.16), fold);
    return mix(under, lit, cover * mix(0.80, 0.62, u_dark));
}

vec3 scene(vec2 p, float blur_px) {
    vec2 q = p / u_res.x;
    float h = u_res.y / u_res.x;
    float blur = max(blur_px, 0.8) / u_res.x;
    vec3 c = mix(mix(vec3(0.925, 0.937, 0.950), vec3(0.840, 0.862, 0.888), q.y / h),
                 mix(vec3(0.070, 0.082, 0.102), vec3(0.030, 0.036, 0.048), q.y / h), u_dark);
    float w = q.y + 0.42 * (q.x - 0.5) + 0.085 * sin(q.x * 4.6 + u_phase) + 0.030 * sin(q.x * 9.0 - u_phase * 1.6);
    c = ribbon(c, w, h * 0.22, h * 0.115, u_pal[0], blur);
    c = ribbon(c, w, h * 0.52, h * 0.100, u_pal[1], blur);
    c = ribbon(c, w, h * 0.81, h * 0.115, u_pal[2], blur);
    return c;
}

