// The solids (src/solid.rs): the controllers and the home's 3D models. World-space normal, colour, texture
// coordinates to the fragment shader.
// Compiled to solid.vert.spv: glslangValidator -V solid.vert -o solid.vert.spv
#version 450
layout(location = 0) in vec3 pos;
layout(location = 1) in vec3 nrm;
layout(location = 2) in vec3 col;
layout(location = 3) in vec2 uv;
layout(push_constant) uniform P {
    mat4 mvp;
    vec4 rot0, rot1, rot2; // the model's turn (columns), for the normals
    vec4 light;            // see solid.frag
} p;
layout(location = 0) out vec3 vn;
layout(location = 1) out vec3 vc;
layout(location = 2) out vec2 vuv;
void main() {
    gl_Position = p.mvp * vec4(pos, 1.0);
    vn = mat3(p.rot0.xyz, p.rot1.xyz, p.rot2.xyz) * nrm;
    vc = col;
    vuv = uv;
}
