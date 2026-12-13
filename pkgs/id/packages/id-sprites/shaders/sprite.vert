#version 300 es
// Draw TRIANGLES with three vertices, vertex IDs 0, 1, 2.
out vec2 v_uv;
void main(){
    vec2 p = vec2(gl_VertexID == 1 ? 2. : 0., gl_VertexID == 2 ? 2. : 0.);
    v_uv = vec2(p.x,1.-p.y);
    gl_Position = vec4(p*2.-1.,0.,1.);
}
