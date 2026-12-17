// Head tracking for the remote immersive space: ARKit's C API, which macOS 26 has (Swift's WorldTrackingProvider
// and ar_session_create aren't available there). A session on macOS talks to the headset through the endpoint the
// compositor layer is given; ar_session_create_with_endpoint isn't in the headers, so it is declared here (SPI: it
// may change).
#import <ARKit/ARKit.h>
#import <Network/Network.h>
#include "bridge.h"

extern ar_session_t ar_session_create_with_endpoint(nw_endpoint_t endpoint);

static ar_session_t session;
static ar_world_tracking_provider_t provider;

uint32_t cs_tracking_start(void* endpoint)
{
    if (endpoint == NULL)
        return 0;
    ar_world_tracking_configuration_t configuration = ar_world_tracking_configuration_create();
    provider = ar_world_tracking_provider_create(configuration);
    ar_data_providers_t providers = ar_data_providers_create();
    ar_data_providers_add_data_provider(providers, provider);
    session = ar_session_create_with_endpoint((__bridge nw_endpoint_t)endpoint);
    if (session == nil)
        return 0;
    ar_session_run(session, providers);
    return 1;
}

uint32_t cs_tracking_head(double time, float* out)
{
    if (provider == nil)
        return 0;
    ar_device_anchor_t anchor = ar_device_anchor_create();
    if (ar_world_tracking_provider_query_device_anchor_at_timestamp(provider, time, anchor) != ar_device_anchor_query_status_success)
        return 0;
    simd_float4x4 m = ar_anchor_get_origin_from_anchor_transform(anchor);
    for (int c = 0; c < 4; c++)
        for (int r = 0; r < 4; r++)
            out[c * 4 + r] = m.columns[c][r];
    return 1;
}
