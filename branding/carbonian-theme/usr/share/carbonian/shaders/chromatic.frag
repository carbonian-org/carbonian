// chromatic aberration: red and blue pulled apart, more and more towards the edges
void main() {
	vec2 c = uv - 0.5;
	float k = 0.0035 * dot(c, c) * 4.0;
	vec3 col = vec3(texture2D(tex, uv - c * k).r, texture2D(tex, uv).g, texture2D(tex, uv + c * k).b);
	gl_FragColor = vec4(col, 1.0);
}
