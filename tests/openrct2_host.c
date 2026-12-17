/* Plays OpenRCT2's side of RendererPluginApi.h: loads the plugin in argv[1], hands it a painted frame through the
 * API and prints what it drew and how its camera turned. */
#include "RendererPluginApi.h"

#include <dlfcn.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

#if UINTPTR_MAX == UINT64_MAX
_Static_assert(sizeof(OpenRCT2RendererImageInfo) == 32, "OpenRCT2RendererImageInfo");
_Static_assert(sizeof(OpenRCT2RendererHost) == 48, "OpenRCT2RendererHost");
_Static_assert(sizeof(OpenRCT2RendererPaintedImage) == 64, "OpenRCT2RendererPaintedImage");
_Static_assert(sizeof(OpenRCT2RendererColumn) == 32, "OpenRCT2RendererColumn");
_Static_assert(sizeof(OpenRCT2RendererFrame) == 56, "OpenRCT2RendererFrame");
_Static_assert(sizeof(OpenRCT2RendererView) == 28, "OpenRCT2RendererView");
_Static_assert(sizeof(OpenRCT2RendererPlugin) == 104, "OpenRCT2RendererPlugin");
#endif

/* The game's images, with colours in the high bits: SPRITE is 2×2, NONE has no pixels, TEXT is 1×1 and changes
 * each time it is drawn (scrolling text), MASK is a 2×2 mask the image drawn through it shows through */
#define COLOURS (1ull << 40)
#define SPRITE (COLOURS | 1u)
#define NONE 2u
#define TEXT 3u
#define MASK 4u
static int imageCalls = 0;
static int textDraws = 0;

static uint32_t getImage(uint64_t image, uint64_t masked, uint32_t zoom, int32_t x, int32_t y, OpenRCT2RendererImageInfo* info)
{
    (void)zoom;
    (void)x;
    (void)y;
    imageCalls++;
    if (image == NONE || (image == MASK && masked != SPRITE))
        return 0;
    memset(info, 0, sizeof *info);
    info->width = info->height = image == TEXT ? 1 : 2;
    info->flags = image == TEXT ? OPENRCT2_RENDERER_IMAGE_CHANGES : 0;
    return 1;
}

static void drawImage(uint64_t image, uint64_t masked, uint32_t zoom, int32_t x, int32_t y, uint8_t* pixels, uint32_t pitch)
{
    (void)zoom;
    (void)x;
    (void)y;
    (void)masked;
    if (image == TEXT)
    {
        pixels[0] = (uint8_t)(5 + ++textDraws);
        return;
    }
    const uint8_t base = image == MASK ? 8 : 1;
    pixels[0] = base;
    pixels[1] = image == MASK ? base : 2;
    pixels[pitch] = image == MASK ? base : 3;
    pixels[pitch + 1] = image == MASK ? base : 4;
}

static uint32_t leanChoice = 1;

/* The player's choices: the lean option is the one the test changes, the drawing option stays the default */
static uint32_t getOptionChoice(const char* id)
{
    return strcmp(id, "lean") == 0 ? leanChoice : 0;
}

static void getPalette(uint8_t* rgba)
{
    memset(rgba, 0, 1024);
}

static int32_t getLandHeight(int32_t x, int32_t y)
{
    (void)x;
    (void)y;
    return 0;
}

static int fail(const char* what)
{
    fprintf(stderr, "%s\n", what);
    return 1;
}

/* Draws the frame and prints its rows, or returns nonzero */
static int draw(const OpenRCT2RendererPlugin* plugin, void* renderer, const OpenRCT2RendererFrame* frame, const char* label)
{
    uint8_t pixels[12] = { 0 };
    if (plugin->draw_viewport(renderer, frame, pixels, 4, 1.0) == 0)
        return fail(plugin->last_error(renderer));
    printf("%s|%d", label, imageCalls);
    for (int y = 0; y < 3; y++)
        printf("|%d%d%d%d", pixels[y * 4], pixels[y * 4 + 1], pixels[y * 4 + 2], pixels[y * 4 + 3]);
    printf("\n");
    return 0;
}

int main(int argc, char** argv)
{
    if (argc != 2)
        return 2;
    void* library = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (library == NULL)
        return fail(dlerror());
    OpenRCT2RendererPluginFn entry = (OpenRCT2RendererPluginFn)dlsym(library, OPENRCT2_RENDERER_PLUGIN_SYMBOL);
    if (entry == NULL)
        return fail("no " OPENRCT2_RENDERER_PLUGIN_SYMBOL);
    if (entry(OPENRCT2_RENDERER_API_VERSION + 1) != NULL)
        return fail("answered another version");
    const OpenRCT2RendererPlugin* plugin = entry(OPENRCT2_RENDERER_API_VERSION);
    if (plugin == NULL || plugin->struct_size < sizeof *plugin)
        return fail("bad plugin");
    printf("%s|%s\n", plugin->id, plugin->name);

    const OpenRCT2RendererHost host = { (uint32_t)sizeof host, getImage, drawImage, getLandHeight, getOptionChoice, getPalette };
    void* renderer = plugin->create(&host);
    if (renderer == NULL)
        return fail("no renderer");

    /* One column over the viewport's view (100, 50, 4 × 3): the sprite at its top-left, an image without pixels,
     * the mask with the sprite through it beside it, and changing text in the bottom right corner */
    OpenRCT2RendererPaintedImage images[4];
    memset(images, 0, sizeof images);
    images[0].image = SPRITE;
    images[0].x = 100;
    images[0].y = 50;
    images[0].bounds_max[0] = images[0].bounds_max[1] = images[0].bounds_max[2] = 4;
    images[1] = images[0];
    images[1].image = NONE;
    images[2] = images[0];
    images[2].image = MASK;
    images[2].masked = SPRITE;
    images[2].x = 102;
    images[3] = images[0];
    images[3].image = TEXT;
    images[3].x = 103;
    images[3].y = 52;
    const OpenRCT2RendererColumn column = { 100, 50, 104, 53, images, 4 };
    OpenRCT2RendererView frameView;
    memset(&frameView, 0, sizeof frameView);
    frameView.struct_size = sizeof frameView;
    frameView.view_x = 100;
    frameView.view_y = 50;
    frameView.width = 4;
    frameView.height = 3;
    OpenRCT2RendererFrame frame;
    memset(&frame, 0, sizeof frame);
    frame.struct_size = sizeof frame;
    frame.view = &frameView;
    frame.columns = &column;
    frame.column_count = 1;
    frame.frame_width = 640;
    frame.frame_height = 480;
    frame.backing = 9;

    for (int pass = 0; pass < 2; pass++)
        if (draw(plugin, renderer, &frame, "draw") != 0)
            return 1;

    /* The options for the game's menu: the plugin lists them, and the game sets the choices */
    for (uint32_t i = 0; i < plugin->option_count; i++)
    {
        const OpenRCT2RendererOption* option = &plugin->options[i];
        printf("option|%s|%s|%u|%u\n", option->id, option->name, option->choice_count, option->default_choice);
    }

    /* Panning leans the eye, so the plugin wants the view, until it settles once the view stops */
    OpenRCT2RendererView view;
    memset(&view, 0, sizeof view);
    view.struct_size = sizeof view;
    view.width = 800;
    view.height = 400;
    /* With the lean option off the view stays the game's; on, panning wants it until it settles */
    for (uint32_t lean = 0; lean < 2; lean++)
    {
        leanChoice = lean;
        const double base = 30.0 + lean * 20.0;
        uint32_t panning = 0;
        for (int step = 0; step < 10; step++)
        {
            view.view_x = step * 8;
            plugin->update(renderer, &view, base + step / 60.0);
            panning = plugin->wants_viewport(renderer);
        }
        for (int step = 10; step < 400; step++)
            plugin->update(renderer, &view, base + step / 60.0);
        printf("lean|%u|%u|%u\n", lean, panning, plugin->wants_viewport(renderer));
    }

    frameView.width = 0;
    uint8_t pixel = 0;
    printf("bad|%u|%s\n", plugin->draw_viewport(renderer, &frame, &pixel, 4, 2.0), plugin->last_error(renderer));

    const uint32_t held = plugin->begin_rotation(renderer, 1, 10.0);
    const uint32_t wants = plugin->wants_viewport(renderer);
    const int32_t early = plugin->update(renderer, NULL, 10.01);
    const int32_t due = plugin->update(renderer, NULL, 11.0);
    plugin->begin_rotation(renderer, -1, 20.0);
    printf("camera|%u|%u|%d|%d|%d\n", held, wants, early, due, plugin->destroy(renderer));
    dlclose(library);
    return 0;
}
