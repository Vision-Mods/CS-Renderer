        // CS3D Renderer's benchmark (examples/bench), --whole-viewport: once the park shows, renders the main viewport
        // over and over, timed (the plugin's update before the clock starts), then quits
        if (const char* bench = std::getenv("CS3D_BENCH"); bench && std::getenv("CS3D_BENCH_WHOLE") && gLegacyScene == LegacyScene::playing)
        {
            auto* win = WindowGetMain();
            if (win && win->viewport && !win->viewport->flags.has(ViewportFlag::renderingInhibited))
            {
                const auto setting = [](const char* name, int fallback) {
                    const char* value = std::getenv(name);
                    return value != nullptr ? std::atoi(value) : fallback;
                };
                auto* vp = win->viewport;
                const bool pan = std::string_view(bench) == "pan";
                const int width = setting("CS3D_BENCH_WIDTH", 2560), height = setting("CS3D_BENCH_HEIGHT", 1440);
                const auto centre = vp->viewPos + ScreenCoordsXY(vp->ViewWidth() / 2, vp->ViewHeight() / 2);
                vp->width = width;
                vp->height = height;
                vp->pos = { 0, 0 };
                const auto base = centre - ScreenCoordsXY(vp->ViewWidth() / 2, vp->ViewHeight() / 2);
                std::vector<PaletteIndex> data(width * height);
                RenderTarget target{};
                target.DrawingEngine = rt.DrawingEngine;
                target.width = width;
                target.height = height;
                target.bits = data.data();
                std::printf("CS3D_BENCH_INFO %dx%d zoom=%d rotation=%d x=%d y=%d pan=%d\n", width, height,
                            static_cast<int8_t>(vp->zoom), vp->rotation, base.x, base.y, pan);
                const int warmup = setting("CS3D_BENCH_WARMUP", 100), samples = setting("CS3D_BENCH_SAMPLES", 150);
                for (int i = 0; i < warmup + samples; i++)
                {
                    // An 80-frame triangle: the same lateral pan every run, with the simulation frozen
                    const int offset = i % 80 < 40 ? (i % 40) * 4 : (40 - i % 40) * 4;
                    vp->viewPos = base + ScreenCoordsXY(pan ? vp->zoom.ApplyTo(offset - 80) : 0, 0);
                    gBenchWhole = 1;
                    gBenchTime = 100.0 + i / 60.0;
                    gBenchDrew = 0;
                    gBenchImages = 0;
                    RendererPlugins::Update();
                    const auto start = std::chrono::steady_clock::now();
                    ViewportRender(target, vp);
                    const auto ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - start).count();
                    if (i >= warmup)
                        std::printf("CS3D_BENCH_FRAME,%.6f,%d,%d\n", ms, gBenchDrew, gBenchImages);
                }
                std::printf("CS3D_BENCH_DONE\n");
                std::fflush(stdout);
                std::_Exit(0);
            }
        }
