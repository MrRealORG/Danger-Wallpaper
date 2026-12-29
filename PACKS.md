# Make a live 3D wallpaper

Open **Settings → Import…** and select **Opal.wallpeper** to try the included design. Drag on the bare desktop to spin the sculpture. Press **Ctrl + Alt + L** to see the full-screen clock. Scroll to change the size. Click **Lock PC** to request a Windows lock. Click elsewhere or press Esc to return.

## Build your first pack

1. Choose a built-in scene, material and clock in Settings. Select **Export…** and save a copy. You can also start from Opal.
2. Rename the copy from `.wallpeper` to `.zip` and extract it. Open `wallpaper.ini` in a text editor and change the settings. Save as UTF-8. For example, try this preset with no model file.

```ini
scene = gyre
material = glass
object_size = 0.48
bg_top = #061028
bg_bottom = #175763
rim_color = #98FFF0
clock = true
clock_style = pearl
clock_size = 1.2
clock_date = true
clock_seconds = false
clock_24h = true
```

3. For your own geometry, set `scene = object` and add `model.obj`. Export a centered mesh from Blender as Wavefront OBJ with transforms applied and faces triangulated. Opal shows how it works.
4. Select the files **inside** the folder and compress them into a standard ZIP. Rename it to `Your Name.wallpeper`. Import also accepts `.wallpaper` and `.zip`.

## Format

- Use exactly `wallpaper.ini` and, for object scenes only, `model.obj` at the archive root. Store or Deflate compression works. Keep the INI under 16 KiB and the model under 8 MiB.
- Scenes include orbit, bloom, gyre, pearls, ripple, twist, alpenglow, landscape, ocean, space and object. Materials include ceramic, chrome, glass and gold. Object size ranges from 0.2 to 0.9. Object colors are hex RGB. Clock sizes range from 0.4 to 1.65. Use glass or pearl for the live clock.
- OBJ reads positions and positive, one-based face indices. Use up to 150,000 positions and 100,000 triangles. Convex faces up to 64 corners are supported. The renderer computes flat normals and fits the mesh to the scene. Scripts, external textures, GLB and animation tracks are outside this pack format.
- Import replaces the active design. Export your existing preset first to keep it. Frame rate, anti-aliasing and the sign-in animation preference stay local. Dragged positions reset. Imported meshes are copied into `%LOCALAPPDATA%\Blood Wallpaper\Models`. The original ZIP can be moved.

## Windows sign-in

The live clock is a display on an unlocked desktop. **Win + L** always locks Windows directly. **Set lock screen picture** sends a still frame to Windows. Windows controls the secure clock, Windows Hello availability and sign-in prompts. **Animate wallpaper after sign-in** brings back the live scene and eases into your desktop once Windows reports a successful unlock.
