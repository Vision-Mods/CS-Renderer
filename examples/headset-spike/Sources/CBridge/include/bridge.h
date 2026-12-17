#include <stdint.h>

typedef struct Headset Headset;

Headset* cs_headset_create(uint32_t srgb);
uint32_t cs_headset_draw(Headset* headset, void* device, void* texture, uint32_t width, uint32_t height,
                         uint32_t layers, uint32_t is_array, const float* view_proj);
void cs_headset_destroy(Headset* headset);

/* Starts tracking through the headset's nw_endpoint_t; 0 when it can't */
uint32_t cs_tracking_start(void* endpoint);
/* The head's pose in the space (column major) at a mach absolute time in seconds; 0 when there is none yet */
uint32_t cs_tracking_head(double time, float* out);
