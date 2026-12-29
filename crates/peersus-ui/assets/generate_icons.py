#!/usr/bin/env python3
"""Generate Android's icons from the one drawing of the sign, `assets/icon/peersus-mark.svg`."""
import argparse
from pathlib import Path
import re
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[3]
SIGN = ROOT / "assets/icon/peersus-mark.svg"
RES = ROOT / "android/app/src/main/res"
ANDROID = "http://schemas.android.com/apk/res/android"
SVG = "http://www.w3.org/2000/svg"
ET.register_namespace("android", ANDROID)
# The smallest circle around the sign, in the units of its drawing, and the part of a layer it takes: what every shape of mask leaves whole.
MIDDLE, RADIUS, WHOLE = (27.11, 30.6), 35.9, 66 / 108
BOX = 64


def android(**attributes):
    return {f"{{{ANDROID}}}{name}": value for name, value in attributes.items()}


def argb(color, opacity):
    if not re.fullmatch(r"#[0-9a-fA-F]{6}", color):
        raise ValueError(f"Expected a literal color: {color}")
    return f"#{round(float(opacity) * 255):02x}{color[1:]}"


def circle(element):
    x, y, r = (float(element.attrib[key]) for key in ("cx", "cy", "r"))
    return f"M{x - r:g} {y:g}A{r:g} {r:g} 0 1 0 {x + r:g} {y:g}A{r:g} {r:g} 0 1 0 {x - r:g} {y:g}z"


def resources():
    source = ET.parse(SIGN).getroot()
    if source.attrib.get("viewBox") != f"0 0 {BOX} {BOX}":
        raise ValueError(f"The sign is drawn in a box of {BOX}")
    flat = []
    for element in source:
        tag, a = element.tag.removeprefix(f"{{{SVG}}}"), element.attrib
        if tag not in ("path", "circle") or a.keys() - {"d", "cx", "cy", "r", "fill", "fill-opacity"}:
            raise ValueError(f"Not a flat shape: {tag} {sorted(a)}")
        flat.append(android(pathData=a["d"] if tag == "path" else circle(element),
                            fillColor=argb(a["fill"], a.get("fill-opacity", "1"))))

    def drawn(size, side):
        return ET.Element("vector", android(width=size, height=size, viewportWidth=f"{side:g}", viewportHeight=f"{side:g}"))

    def put(holder):
        for shape in flat:
            ET.SubElement(holder, "path", shape)

    # On the home screen the sign has nothing behind it, so this is a plain picture: a launcher puts a ground of its own behind an adaptive
    # icon, also behind one whose background is transparent.
    bare = drawn("48dp", BOX)
    put(bare)
    # Smart Launcher makes one of it all the same, and chooses the ground by the colour it finds most of, whatever its opacity: white for a
    # dark one, as the sign's is, and nearly black for a light one. The disc is light and one part in 255 opaque, so nobody sees it.
    launcher = ET.Element("layer-list")
    disc = ET.SubElement(ET.SubElement(launcher, "item"), "shape", android(shape="oval"))
    ET.SubElement(disc, "solid", android(color="#01ffff00"))
    ET.SubElement(launcher, "item", android(drawable="@drawable/ic_launcher_foreground"))
    # Where the system shows the application itself it makes a plain picture smaller and puts it on a plate, a white one for this sign. It
    # gets one on black, whose margins belong to the picture: a phone may leave out an inset around it.
    side = 2 * RADIUS / WHOLE
    round_ = drawn("108dp", side)
    across, down = (f"{side / 2 - middle:g}" for middle in MIDDLE)
    put(ET.SubElement(round_, "group", android(translateX=across, translateY=down)))
    application = ET.Element("adaptive-icon")
    ET.SubElement(application, "background", android(drawable="@android:color/black"))
    ET.SubElement(application, "foreground", android(drawable="@drawable/ic_application_foreground"))
    return {"drawable/ic_launcher_foreground.xml": bare, "mipmap-anydpi-v26/ic_launcher.xml": launcher,
            "drawable/ic_application_foreground.xml": round_, "mipmap-anydpi-v26/ic_application.xml": application}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    for relative, element in resources().items():
        dest = RES / relative
        ET.indent(element, space="  ")
        data = ET.tostring(element, encoding="utf-8", xml_declaration=True)
        if args.check:
            if not dest.is_file() or dest.read_bytes() != data:
                parser.error(f"Generated resource is stale: {relative}")
        elif not dest.is_file() or dest.read_bytes() != data:
            dest.write_bytes(data)


if __name__ == "__main__":
    main()
