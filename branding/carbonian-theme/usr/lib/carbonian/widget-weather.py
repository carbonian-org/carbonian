#!/usr/bin/python3
# The Carbonian weather widget's drawing: wttr.in's JSON on stdin, the place as the argument.
import json, sys, datetime
place = sys.argv[1].replace('+', ' ') if len(sys.argv) > 1 else ''
try:
    d = json.load(sys.stdin)
except Exception:
    sys.exit(0)
M, D, B, R = "\033[35m", "\033[90m", "\033[1m", "\033[0m"   # the accent, grey, bold, reset
Y, W, BL, GR, BW = "\033[93m", "\033[37m", "\033[34m", "\033[90m", "\033[97m"
def glyph(code):   # Nerd Font weather icons (Symbols Nerd Font)
    c = int(code)
    if c == 113: return ""                                  # sunny
    if c == 116: return ""                                  # partly cloudy
    if c in (119, 122): return ""                           # cloudy
    if c in (143, 248, 260): return ""                      # fog
    if c in (200, 386, 389, 392, 395): return ""            # thunder
    if c in (179, 182, 185, 227, 230, 317, 320, 323, 326, 329, 332, 335, 338, 350, 362, 365, 368, 371, 374, 377):
        return ""                                           # snow, sleet
    return ""                                               # rain, drizzle
# ---- now: a drawing of the condition and the temperature ----
# Only the terminal's ANSI colours 0-15 are used, which are the palette's: nothing is a fixed RGB.
ART = {
    "sun":     [Y + r"    \   |   /    ", Y + r"     .---.      ", Y + r" ---(     )---  ", Y + r"     `---'      ", Y + r"    /   |   \    "],
    "moon":    [BW + r"     _.._       ", BW + r"   .' .-'`      ", BW + r"  /  /          ", BW + r"  |  |          ", BW + r"  \  '.___.;    "],
    "part":    [Y + r"   \  /         ", Y + r" _ /\"\"" + W + r".-.      ", Y + r"   \_" + W + r"(   ).    ", Y + r"   /" + W + r"(___(__)   ", " " * 15],
    "partn":   [BW + r"   _.._         ", BW + r"  ' .-'" + W + r".-.    ", BW + r"    / " + W + r"(   ).   ", W + r"     (___(__)  ", " " * 15],
    "cloud":   [" " * 15, W + r"      .--.     ", W + r"   .-(    ).   ", W + r"  (___.__)__)  ", " " * 15],
    "fog":     [" " * 15, GR + r" _ - _ - _ - _ ", GR + r"  _ - _ - _ -  ", GR + r" _ - _ - _ - _ ", GR + r"  _ - _ - _ -  "],
    "rain":    [W + r"      .-.      ", W + r"     (   ).    ", W + r"    (___(__)   ", BL + r"     ' ' ' '   ", BL + r"    ' ' ' '    "],
    "heavy":   [W + r"      .-.      ", W + r"     (   ).    ", W + r"    (___(__)   ", BL + r"    \ \ \ \    ", BL + r"     \ \ \ \   "],
    "thunder": [W + r"      .-.      ", W + r"     (   ).    ", W + r"    (___(__)   ", Y + r"      /_ /_    ", Y + r"       /  /    "],
    "snow":    [W + r"      .-.      ", W + r"     (   ).    ", W + r"    (___(__)   ", BW + r"     *  *  *   ", BW + r"    *  *  *    "],
}
def kind(code, night):
    c = int(code)
    if c == 113: return "moon" if night else "sun"
    if c == 116: return "partn" if night else "part"
    if c in (119, 122): return "cloud"
    if c in (143, 248, 260): return "fog"
    if c in (200, 386, 389, 392, 395): return "thunder"
    if c in (179, 182, 185, 227, 230, 317, 320, 323, 326, 329, 332, 335, 338, 350, 362, 365, 368, 371, 374, 377): return "snow"
    if c in (302, 308, 314, 356, 359): return "heavy"
    return "rain"
DIG = {"0": ("┌─┐", "│ │", "└─┘"), "1": (" ╷ ", " │ ", " ╵ "), "2": ("╶─┐", "┌─┘", "└─╴"),
       "3": ("╶─┐", " ─┤", "╶─┘"), "4": ("╷ ╷", "└─┤", "  ╵"), "5": ("┌─╴", "└─┐", "╶─┘"),
       "6": ("┌─╴", "├─┐", "└─┘"), "7": ("╶─┐", "  │", "  ╵"), "8": ("┌─┐", "├─┤", "└─┘"),
       "9": ("┌─┐", "└─┤", "╶─┘"), "-": ("   ", "───", "   ")}
def big(text):
    rows = ["", "", ""]
    for ch in text:
        for i in range(3):
            rows[i] += DIG.get(ch, ("   ",) * 3)[i] + " "
    return rows
cur = (d.get("current_condition") or [{}])[0]
if cur:
    hour = datetime.datetime.now().hour
    night = hour >= 18 or hour < 6
    art = ART[kind(cur.get("weatherCode", 122), night)]
    desc = ((cur.get("weatherDesc") or [{}])[0].get("value") or "").strip()
    digits = big(str(cur.get("temp_C", "?")))
    right = [
        f"{M}{B}{place}{R}",
        f"{D}{desc}{R}",
        f"{B}{M}{digits[0]}{R}",
        f"{B}{M}{digits[1]}{R}{M}°C{R}",
        f"{B}{M}{digits[2]}{R}",
        f"{D}feels{R} {cur.get('FeelsLikeC', '?')}°  {D}humidity{R} {cur.get('humidity', '?')}%",
        f"{D}wind{R} {cur.get('windspeedKmph', '?')} km/h  {D}rain{R} {cur.get('precipMM', '0')} mm",
    ]
    print()
    for i in range(max(len(art), len(right))):
        left = art[i] if i < len(art) else " " * 15
        print(" " + left + R + "  " + (right[i] if i < len(right) else "") + R)
now = datetime.datetime.now()
hours = []
for day in d.get("weather", [])[:2]:
    date = datetime.date.fromisoformat(day["date"])
    for h in day["hourly"]:
        t = datetime.datetime.combine(date, datetime.time(int(h["time"]) // 100))
        if t > now:
            hours.append((t, h))
print()
print(f" {M}next hours{R}")
cells = []
for t, h in hours[:4]:
    g, temp = glyph(h["weatherCode"]), h["tempC"]
    if t.hour >= 18 or t.hour < 6:   # at night: the moon, not the sun
        g = {"": "", "": ""}.get(g, g)
    cells.append(f"{D}{t:%Hh}{R} {g} {B}{temp}°{R}")
print(" " + "  ".join(cells))
print()
print(f" {M}next days{R}")
names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
for day in d.get("weather", [])[1:3]:
    date = datetime.date.fromisoformat(day["date"])
    noon = day["hourly"][4]
    rain = max(int(h.get("chanceofrain", 0)) for h in day["hourly"])
    g, lo, hi, name = glyph(noon["weatherCode"]), day["mintempC"], day["maxtempC"], names[date.weekday()]
    print(f" {D}{name} {date.day:02d}{R}  {g}  {B}{lo}–{hi}°{R}  {D}rain {rain}%{R}")