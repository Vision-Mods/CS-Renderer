// CS3D Renderer's benchmark (examples/bench): linked into both games' timing builds. The games run in the background
// (scripts/bench keeps them from taking focus), where macOS would nap them once their windows are hidden: a run holds
// a user-initiated, latency-critical activity so it is timed at full speed wherever its window is.
#import <Foundation/Foundation.h>
#include <stdlib.h>

__attribute__((constructor)) static void cs3dBenchAwake(void)
{
    static id activity;
    if (getenv("CS3D_BENCH") != NULL)
        activity = [[NSProcessInfo processInfo] beginActivityWithOptions:NSActivityUserInitiated | NSActivityLatencyCritical
                                                                  reason:@"CS3D Renderer benchmark"];
}
