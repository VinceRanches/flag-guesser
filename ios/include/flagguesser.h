// C API of the Rust core (src/ffi.rs) for the iOS app.
//
// Written by hand and shared by Swift and the Metal shaders, which read the
// quads straight from a buffer. Both sides check the struct sizes.
//
// Everything runs on the main thread. Sizes and positions are in pixels,
// with the origin at the top left.

#ifndef FLAGGUESSER_H
#define FLAGGUESSER_H

#ifdef __METAL_VERSION__
#include <metal_stdlib>
#define FG_STATIC_ASSERT static_assert
#else
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#define FG_STATIC_ASSERT _Static_assert
#endif

typedef enum FgKind : uint32_t {
    FgKindPanel = 0, // frosted glass or a flat tint, with a soft shadow
    FgKindFlag = 1,  // a colour image with rounded corners
    FgKindMask = 2,  // text or an icon: coverage tinted with `tint`
} FgKind;

typedef struct FgRect {
    float x, y, w, h;
} FgRect;

// What the backdrop, and the glass that refracts it, depend on.
typedef struct FgGlobals {
    float width, height;
    float dp; // pixels per dp
    float dark;
    float phase; // of the ribbon wave, in radians
    float palette[3][3];
} FgGlobals;
FG_STATIC_ASSERT(sizeof(FgGlobals) == 56, "FgGlobals differs from src/ffi.rs");

// One quad, blended over the ones before it with premultiplied alpha.
typedef struct FgQuad {
    FgRect quad; // the area to draw on
    FgRect rect; // the shape in it; a panel's shadow reaches further
    float tint[4];
    float radius;
    float shadow; // reach in pixels
    float alpha;
    float edge;       // strength of the hairline that outlines pale flags
    uint32_t clip[4]; // x, y, width, height; inside the screen, never empty
    uint64_t texture; // 0 for panels
    uint32_t kind;    // FgKind
    uint32_t glass;   // 1 = frosted glass over the backdrop, 0 = flat tint
} FgQuad;
FG_STATIC_ASSERT(sizeof(FgQuad) == 96, "FgQuad differs from src/ffi.rs");

#ifndef __METAL_VERSION__

typedef struct FgApp FgApp;

typedef struct FgFrame {
    FgGlobals globals;
    const FgQuad *quads;
    size_t quad_count;
} FgFrame;

typedef struct FgImage {
    uint32_t width, height;
    uint32_t bytes_per_pixel; // 4 = premultiplied RGBA, 1 = coverage
    const uint8_t *data;
} FgImage;

typedef enum FgTouch : uint32_t {
    FgTouchDown = 0,
    FgTouchMove = 1,
    FgTouchUp = 2,
    FgTouchCancel = 3,
} FgTouch;

typedef enum FgEffectKind : uint32_t {
    FgEffectSave = 0, // write `text` to the save file
    FgEffectHapticTap = 1,
    FgEffectHapticConfirm = 2,
    FgEffectHapticReject = 3,
    FgEffectDarkStatusBar = 4,  // dark icons, for the light theme
    FgEffectLightStatusBar = 5, // light icons, for the dark theme
    FgEffectFinish = 6,         // back was pressed on the home screen
} FgEffectKind;

typedef struct FgEffect {
    FgEffectKind kind;
    const uint8_t *text; // UTF-8, not terminated; only for FgEffectSave
    size_t text_len;
} FgEffect;

// Starts the app from the contents of the save file (NULL and 0 if none).
FgApp *_Nonnull fg_new(const uint8_t *_Nullable save, size_t len);
void fg_free(FgApp *_Nonnull app);

// Screen size, pixels per point, and the safe area at the top and bottom.
void fg_resize(FgApp *_Nonnull app, float width, float height, float scale,
               float inset_top, float inset_bottom);
void fg_touch(FgApp *_Nonnull app, FgTouch phase, float x, float y);
void fg_back(FgApp *_Nonnull app);
void fg_set_system_dark(FgApp *_Nonnull app, bool dark);

// Advances to `time` (seconds) and lays out the screen. The frame is valid
// until the next call to fg_frame or fg_scene.
const FgFrame *_Nonnull fg_frame(FgApp *_Nonnull app, double time);

// Pixels of a texture named by the last frame, valid until the next call.
// An id always means the same image. False if the id is not in use.
bool fg_texture(FgApp *_Nonnull app, uint64_t id, FgImage *_Nonnull out);

// Takes the next pending effect, valid until the next call. False if none.
bool fg_next_effect(FgApp *_Nonnull app, FgEffect *_Nonnull out);

// Whether another frame is needed. Input makes it true again.
bool fg_is_animating(const FgApp *_Nonnull app);

// The screens in docs/, by index, for tests; NULL past the last one. Only in
// libraries built with the `scenes` feature.
const FgFrame *_Nullable fg_scene(FgApp *_Nonnull app, size_t index,
                                  const char *_Nullable *_Nonnull name);

#endif // __METAL_VERSION__
#endif // FLAGGUESSER_H
