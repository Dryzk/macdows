"""Finder layout for dmgbuild. Both visible items use native Finder icons."""
format = "UDZO"
filesystem = "HFS+"
files = ["Macdows.app"]
symlinks = {"Applications": "/Applications"}
# Leave the signed bundle untouched. Setting a Finder extension flag adds metadata.
background = "install.tiff"
icon = "Macdows.app/Contents/Resources/Macdows.icns"
window_rect = ((120, 120), (640, 340))
icon_locations = {"Macdows.app": (155, 133), "Applications": (485, 133)}
icon_size = 108
text_size = 14
default_view = "icon-view"
