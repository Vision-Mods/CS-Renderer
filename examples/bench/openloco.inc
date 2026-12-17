        // CS3D Renderer's benchmark (examples/bench): renders the main viewport over and over, timed, then quits
        if (const auto* mode = std::getenv("CS3D_BENCH"))
        {
            const auto setting = [](const char* name, int fallback) {
                const auto* value = std::getenv(name);
                return value != nullptr ? std::atoi(value) : fallback;
            };
            auto* window = WindowManager::getMainWindow();
            auto* viewport = window->viewports[0];
            int centerX = viewport->viewX + viewport->viewWidth / 2;
            int centerY = viewport->viewY + viewport->viewHeight / 2;
            if (const auto* center = std::getenv("CS3D_BENCH_CENTER"))
                std::sscanf(center, "%d,%d", &centerX, &centerY);
            const bool pan = std::string(mode) == "pan";
            const int warmup = setting("CS3D_BENCH_WARMUP", 180), samples = setting("CS3D_BENCH_SAMPLES", 360);
            if (std::getenv("CS3D_BENCH_WHOLE") == nullptr)
            {
                // The game's own frames: its window (the bench's size) drawn as it is each frame, the main view moved
                // as the player moves it, the game ticking 40 times a second of frames between them, untimed. Built
                // in, a still view redraws only what moved and a pan shifts the pixels and draws the strip uncovered;
                // a plugin paints and draws the whole view.
                Config::get().rendererPlugin = std::getenv("CS3D_BENCH_PLUGIN") != nullptr ? "cs3d.renderer" : "";
                viewport->zoom = ZoomLevel{ static_cast<int8_t>(setting("CS3D_BENCH_ZOOM", 0)) };
                viewport->viewWidth = viewport->zoom.applyTo(viewport->width);
                viewport->viewHeight = viewport->zoom.applyTo(viewport->height);
                auto& saved = window->viewportConfigurations[0];
                saved.viewportTargetSprite = EntityId::null;
                const int startX = centerX - viewport->viewWidth / 2;
                saved.savedViewY = centerY - viewport->viewHeight / 2;
                auto& engine = Gfx::getDrawingEngine();
                std::printf("CS3D_BENCH_INFO %dx%d frame, viewport %dx%d zoom=%d center=%d,%d rotation=%d pan=%d\n", Ui::width(),
                            Ui::height(), viewport->width, viewport->height, static_cast<int>(static_cast<int8_t>(viewport->zoom)),
                            centerX, centerY, static_cast<int>(viewport->getRotation()), pan);
                Gfx::invalidateScreen();
                for (int i = 0; i < warmup + samples; ++i)
                {
                    const int phase = i % 120;
                    const int dx = pan ? (phase < 60 ? phase : 120 - phase) * 6 - 180 : 0;
                    saved.savedViewX = startX + viewport->zoom.applyTo(dx);
                    for (int tick = i * 2 / 3; tick < (i + 1) * 2 / 3; ++tick)
                        tickGame();
                    Ui::RendererPlugins::benchTime = 10.0 + i / 60.0;
                    Ui::RendererPlugins::benchDrew = Ui::RendererPlugins::benchImages = 0;
                    const auto t0 = std::chrono::steady_clock::now();
                    Ui::RendererPlugins::update();
                    engine.render();
                    const auto t1 = std::chrono::steady_clock::now();
                    if (i >= warmup)
                        std::printf("CS3D_BENCH_FRAME,%.6f,%d,%d\n", std::chrono::duration<double, std::milli>(t1 - t0).count(),
                                    Ui::RendererPlugins::benchDrew, Ui::RendererPlugins::benchImages);
                }
                std::printf("CS3D_BENCH_DONE\n");
                std::fflush(stdout);
                Ui::RendererPlugins::shutdown();
                return;
            }
            // The whole viewport rendered every frame, whatever draws it: what each renderer costs drawing it all
            // (the world still: what moves makes no difference when everything is drawn)
            const int width = setting("CS3D_BENCH_WIDTH", 2560), height = setting("CS3D_BENCH_HEIGHT", 1440);
            viewport->width = width;
            viewport->height = height;
            viewport->zoom = ZoomLevel{ static_cast<int8_t>(setting("CS3D_BENCH_ZOOM", 0)) };
            viewport->viewWidth = viewport->zoom.applyTo(width);
            viewport->viewHeight = viewport->zoom.applyTo(height);
            const int startX = centerX - viewport->viewWidth / 2;
            const int startY = centerY - viewport->viewHeight / 2;
            viewport->viewY = startY;
            const bool plugin = std::getenv("CS3D_BENCH_PLUGIN") != nullptr;
            Config::get().rendererPlugin = plugin ? "cs3d.renderer" : "";
            std::vector<uint8_t> pixels(width * height);
            Gfx::SoftwareDrawingContext context;
            context.pushRenderTarget({ pixels.data(), viewport->x, viewport->y, width, height, 0 });
            std::printf("CS3D_BENCH_INFO %dx%d zoom=%d center=%d,%d rotation=%d pan=%d plugin=%d\n", width, height,
                        static_cast<int>(static_cast<int8_t>(viewport->zoom)), centerX, centerY,
                        static_cast<int>(viewport->getRotation()), pan, plugin);
            for (int i = 0; i < warmup + samples; ++i)
            {
                // A 120-frame triangle: the same lateral pan every run, about the save's centre
                const int phase = i % 120;
                const int dx = pan ? (phase < 60 ? phase : 120 - phase) * 6 - 180 : 0;
                viewport->viewX = startX + viewport->zoom.applyTo(dx);
                Ui::RendererPlugins::benchTime = 10.0 + i / 60.0;
                Ui::RendererPlugins::benchDrew = Ui::RendererPlugins::benchImages = 0;
                const auto t0 = std::chrono::steady_clock::now();
                Ui::RendererPlugins::update();
                viewport->render(context);
                const auto t1 = std::chrono::steady_clock::now();
                if (i >= warmup)
                    std::printf("CS3D_BENCH_FRAME,%.6f,%d,%d\n", std::chrono::duration<double, std::milli>(t1 - t0).count(),
                                Ui::RendererPlugins::benchDrew, Ui::RendererPlugins::benchImages);
            }
            std::printf("CS3D_BENCH_DONE\n");
            std::fflush(stdout);
            Ui::RendererPlugins::shutdown();
            return;
        }
