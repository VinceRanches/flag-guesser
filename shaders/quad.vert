uniform vec4 u_quad;
out vec2 v_pos;
void main() {
    vec2 corner = vec2(gl_VertexID & 1, gl_VertexID >> 1);
    v_pos = u_quad.xy + corner * u_quad.zw;
    vec2 ndc = v_pos / u_res * 2.0 - 1.0;
    gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
}
