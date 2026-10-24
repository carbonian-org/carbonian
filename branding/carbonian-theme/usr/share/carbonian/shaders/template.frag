// the smallest shader: the scene as it is. Copy it to ~/.config/carbonian/shaders/NAME.frag and change main().
void main() {
	gl_FragColor = vec4(texture2D(tex, uv).rgb, 1.0);
}
