// the built-in look in the open, to change: the curve (the same formula as the compositor's, so the pointer stays
// right), scanlines, a colour mask, the corners, the gain. Reads the numbers of the style in use.
void main() {
	vec2 c = uv * 2.0 - 1.0;
	vec2 s = c * (1.0 + curve.x * c.yx * c.yx);
	vec2 left = (1.0 - abs(s)) * crt_res * 0.5;
	vec3 col = texture2D(tex, s * 0.5 + 0.5).rgb * clamp(left.x, 0.0, 1.0) * clamp(left.y, 0.0, 1.0);
	float row = mod(floor(gl_FragCoord.y), crt.y);
	col *= 1.0 - crt.x * step(crt.y - 1.0, row);
	vec2 d = gl_FragCoord.xy / crt_res - 0.5;
	col *= 1.0 - crt.w * clamp(dot(d, d) * 2.0, 0.0, 1.0);
	gl_FragColor = vec4(col * crt2.x, 1.0);
}
