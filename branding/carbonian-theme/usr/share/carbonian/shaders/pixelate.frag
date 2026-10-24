// chunky pixels: the screen in blocks of 3 by 3 (change `size`)
void main() {
	float size = 3.0;
	vec2 cell = floor(uv * crt_res / size) * size + size * 0.5;
	gl_FragColor = vec4(texture2D(tex, cell / crt_res).rgb, 1.0);
}
