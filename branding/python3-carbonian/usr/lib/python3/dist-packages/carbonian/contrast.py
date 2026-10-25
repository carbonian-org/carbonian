"""WCAG contrast: relative luminance and the ratio of two colours (1 to 21).

    from carbonian import contrast
    contrast.hex_ratio('#c9d0c8', '#121511')                # Oliva's text on its background
    contrast.ratio(contrast.rgb(a), contrast.rgb(b))        # the same on 0..1 triples (filters work on these)

4.5 reads comfortably as text; 3 is the least for large text and icons. Colours are sRGB; channel
values outside 0..1 (after a colour filter) are clamped before the luminance is taken.
"""


def rgb(h):
    """'#rrggbb' -> [r, g, b] in 0..1."""
    h = h.lstrip('#')
    return [int(h[i:i + 2], 16) / 255 for i in (0, 2, 4)]


def lin(c):
    """One sRGB channel (0..1) to linear light."""
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def lum(c):
    """Relative luminance of an [r, g, b] triple in 0..1."""
    r, g, b = (lin(min(1, max(0, x))) for x in c)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ratio(a, b):
    """Contrast ratio of two [r, g, b] triples in 0..1 (order does not matter)."""
    la, lb = lum(a), lum(b)
    return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)


def hex_ratio(a, b):
    """Contrast ratio of two '#rrggbb' colours."""
    return ratio(rgb(a), rgb(b))
