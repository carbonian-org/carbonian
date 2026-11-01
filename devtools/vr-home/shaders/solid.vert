// The controllers' solid (src/solid.rs): world-space normal and colour to the fragment shader.
// Compiled to solid.vert.spv: glslangValidator -V solid.vert -o solid.vert.spv
#version 450
layout(location = 0) in vec3 pos;
layout(location = 1) in vec3 nrm;
layout(location = 2) in vec3 col;
layout(push_constant) uniform P {
    mat4 mvp;
    vec4 rot0, rot1, rot2; // the model's turn (columns), for the normals
} p;
layout(location = 0) out vec3 vn;
layout(location = 1) out vec3 vc;
void main() {
    gl_Position = p.mvp * vec4(pos, 1.0);
    vn = mat3(p.rot0.xyz, p.rot1.xyz, p.rot2.xyz) * nrm;
    vc = col;
}
