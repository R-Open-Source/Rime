# Rime launcher artwork

[Square master](Rime/Assets.xcassets/AppIcon.appiconset/AppIcon.png) · [PICO composite](../psp/design/assets/app-icon/icon_preview.png)

The Preview icon is an unofficial fan illustration of Rei Ayanami reading a paperback. The pose, book, hand, silhouette and flat colors were redrawn with the OpenAI image generator using a [visual reference](https://i2.hdslb.com/bfs/archive/4affdd5961da887a1d1e869f6d8c0e0c6f6dedcf.jpg). The original illustration is not included. The reference artist and permission for redistribution of the character artwork have not been verified. Rime has no official affiliation with the franchise.

## Platform assets

- iOS uses the 1024 × 1024 opaque sRGB master. [macos.sh](../../scripts/macos.sh) builds the ten ICNS representations from it. Each system applies its own mask.
- Windows embeds [rime.ico](../desktop/icons/rime.ico) as resource group 1. Linux uses [rime.png](../desktop/icons/rime.png) and the [desktop entry](../desktop/icons/io.github.ayasukaran.rread.desktop).
- Android uses the [adaptive icon](../android/app/src/main/res/mipmap-anydpi-v26/rime.xml) with a [512 px foreground](../android/app/src/main/res/drawable-nodpi/rime_reader.png).
- PICO uses the two source layers below in back-to-front order. The [composite](../psp/design/assets/app-icon/icon_preview.png) is a preview only. The generated Android [arrays](../psp/app/src/main/res/values/drawables_3d.xml) list the foreground first and keep the distance fields in the same order.

## PICO Space Pro

1. [icon_bg.png](../psp/design/assets/app-icon/icon_bg.png) is a complete blue field with a lighter sweep under the silhouette.
2. [icon_fg2.png](../psp/design/assets/app-icon/icon_fg2.png) keeps the portrait, hand and book together so parallax preserves the reading pose.

ColorSync converted the master to Display P3. The two 1024 × 1024 RGBA layers share the same origin. The registered silhouette and circular coverage masks use 4× supersampling on each axis and box averaging. The sky runs from P3 `#4F80DC` toward `#5487E2`, with a lighter `#7AA6EF` sweep. The gentle base gradient points about 57° clockwise from up, from (0, 1) toward (0.70, 0.55) in top-left normalized coordinates. The stops use encoded P3 interpolation. The nominal 15–100% range flattens at the bright end.

The square master and PICO layers were inspected at launcher sizes, on light and dark backgrounds, and with a simulated foreground offset. The final edit removed a detached page tip at the top of the book. Device hover and store review remain unverified.
