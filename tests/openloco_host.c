/* Plays OpenLoco's side of RendererPluginApi.h: loads the plugin in argv[1], hands it a painted frame through the
 * API and prints what it drew and how its camera turned. */
#include "RendererPluginApi.h"

#include <dlfcn.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

#if UINTPTR_MAX == UINT64_MAX
_Static_assert(sizeof(OpenLocoRendererImageInfo) == 32, "OpenLocoRendererImageInfo");
_Static_assert(sizeof(OpenLocoRendererHost) == 48, "OpenLocoRendererHost");
_Static_assert(sizeof(OpenLocoRendererPaintedImage) == 56, "OpenLocoRendererPaintedImage");
_Static_assert(sizeof(OpenLocoRendererColumn) == 32, "OpenLocoRendererColumn");
_Static_assert(sizeof(OpenLocoRendererFrame) == 56, "OpenLocoRendererFrame");
_Static_assert(sizeof(OpenLocoRendererView) == 28, "OpenLocoRendererView");
_Static_assert(sizeof(OpenLocoRendererPlugin) == 104, "OpenLocoRendererPlugin");
#endif

/* The game's images: 1 is a 2×2 sprite (zoomed out, one pixel), 2 has no pixels */
static int imageCalls = 0;
static int zoomedCalls = 0;

static uint32_t getImage(uint32_t image, uint32_t mask, uint32_t zoom, int32_t x, int32_t y, OpenLocoRendererImageInfo* info)
{
    (void)mask;
    (void)x;
    (void)y;
    if (zoom == 0)
        imageCalls++;
    else
        zoomedCalls++;
    if (image != 1 || zoom > 1)
        return 0;
    memset(info, 0, sizeof *info);
    info->width = info->height = zoom == 0 ? 2 : 1;
    return 1;
}

static void drawImage(uint32_t image, uint32_t mask, uint32_t zoom, int32_t x, int32_t y, uint8_t* pixels, uint32_t pitch)
{
    (void)image;
    (void)mask;
    (void)x;
    (void)y;
    if (zoom != 0)
    {
        pixels[0] = 5;
        return;
    }
    pixels[0] = 1;
    pixels[1] = 2;
    pixels[pitch] = 3;
    pixels[pitch + 1] = 4;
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
static int draw(const OpenLocoRendererPlugin* plugin, void* renderer, const OpenLocoRendererFrame* frame, const char* label, const int* calls)
{
    uint8_t pixels[12] = { 0 };
    if (plugin->draw_viewport(renderer, frame, pixels, 4, 1.0) == 0)
        return fail(plugin->last_error(renderer));
    printf("%s|%d", label, *calls);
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
    OpenLocoRendererPluginFn entry = (OpenLocoRendererPluginFn)dlsym(library, OPENLOCO_RENDERER_PLUGIN_SYMBOL);
    if (entry == NULL)
        return fail("no " OPENLOCO_RENDERER_PLUGIN_SYMBOL);
    if (entry(OPENLOCO_RENDERER_API_VERSION + 1) != NULL)
        return fail("answered another version");
    const OpenLocoRendererPlugin* plugin = entry(OPENLOCO_RENDERER_API_VERSION);
    if (plugin == NULL || plugin->struct_size < sizeof *plugin)
        return fail("bad plugin");
    printf("%s|%s\n", plugin->id, plugin->name);

    const OpenLocoRendererHost host = { (uint32_t)sizeof host, getImage, drawImage, getLandHeight, getOptionChoice, getPalette };
    void* renderer = plugin->create(&host);
    if (renderer == NULL)
        return fail("no renderer");

    int32_t overscanX = 0, overscanY = 0;
    plugin->get_overscan(renderer, 100, 100, &overscanX, &overscanY);
    printf("overscan|%d|%d\n", overscanX, overscanY);

    /* One column over the viewport's view (100, 50, 4 × 3), with the sprite at its top-left and an image without
     * pixels */
    OpenLocoRendererPaintedImage images[2];
    memset(images, 0, sizeof images);
    images[0].image = 1;
    images[0].x = 100;
    images[0].y = 50;
    images[0].bounds_max[0] = images[0].bounds_max[1] = images[0].bounds_max[2] = 4;
    images[1] = images[0];
    images[1].image = 2;
    const OpenLocoRendererColumn column = { 100, 50, 104, 53, images, 2 };
    OpenLocoRendererView frameView;
    memset(&frameView, 0, sizeof frameView);
    frameView.struct_size = sizeof frameView;
    frameView.view_x = 100;
    frameView.view_y = 50;
    frameView.width = 4;
    frameView.height = 3;
    OpenLocoRendererFrame frame;
    memset(&frame, 0, sizeof frame);
    frame.struct_size = sizeof frame;
    frame.view = &frameView;
    frame.columns = &column;
    frame.column_count = 1;
    frame.frame_width = 640;
    frame.frame_height = 480;
    frame.backing = 9;

    for (int pass = 0; pass < 2; pass++)
        if (draw(plugin, renderer, &frame, "draw", &imageCalls) != 0)
            return 1;

    /* Zoomed out (two view units a pixel): the game's zoomed sprite, a pixel */
    OpenLocoRendererFrame zoomed = frame;
    OpenLocoRendererColumn wide = column;
    wide.right = 108;
    wide.bottom = 56;
    OpenLocoRendererView zoomedView = frameView;
    zoomedView.zoom = 1;
    zoomed.view = &zoomedView;
    zoomed.columns = &wide;
    if (draw(plugin, renderer, &zoomed, "zoomed", &zoomedCalls) != 0)
        return 1;

    /* The options for the game's menu: the plugin lists them, and the game sets the choices */
    for (uint32_t i = 0; i < plugin->option_count; i++)
    {
        const OpenLocoRendererOption* option = &plugin->options[i];
        printf("option|%s|%s|%u|%u\n", option->id, option->name, option->choice_count, option->default_choice);
    }

    /* Panning leans the eye, so the plugin wants the view, until it settles once the view stops */
    OpenLocoRendererView view;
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
