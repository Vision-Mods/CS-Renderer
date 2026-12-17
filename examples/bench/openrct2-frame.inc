        void Draw()
        {
            PROFILED_FUNCTION();

            // CS3D Renderer's benchmark (examples/bench): the game's own frames, its windows' drawing timed (Painter),
            // the main view moved as the player moves it and the game running. Built in, a still view redraws only what
            // changed and a pan shifts the pixels and draws the strip uncovered; a plugin paints and draws the whole view.
            static int benchFrame = -30; // frames to settle into the park first
            static ScreenCoordsXY benchBase{};
            const char* bench = std::getenv("CS3D_BENCH");
            WindowBase* main = bench != nullptr && std::getenv("CS3D_BENCH_WHOLE") == nullptr && gLegacyScene == LegacyScene::playing
                ? WindowGetMain()
                : nullptr;
            if (main == nullptr || main->viewport == nullptr || main->viewport->flags.has(ViewportFlag::renderingInhibited)
                || benchFrame++ < 0)
            {
                _drawingEngine->BeginDraw();
                _painter->Paint(*_drawingEngine);
                _drawingEngine->EndDraw();
                return;
            }
            const auto setting = [](const char* name, int fallback) {
                const char* value = std::getenv(name);
                return value != nullptr ? std::atoi(value) : fallback;
            };
            const bool pan = std::string_view(bench) == "pan";
            const int warmup = setting("CS3D_BENCH_WARMUP", 100), samples = setting("CS3D_BENCH_SAMPLES", 150);
            auto* vp = main->viewport;
            if (benchFrame == 1)
            {
                gGamePaused &= ~GAME_PAUSED_NORMAL;
                benchBase = main->savedViewPos;
                std::printf("CS3D_BENCH_INFO %dx%d frame, viewport %dx%d zoom=%d rotation=%d x=%d y=%d pan=%d\n",
                            ContextGetWidth(), ContextGetHeight(), vp->width, vp->height,
                            static_cast<int8_t>(vp->zoom), vp->rotation, benchBase.x, benchBase.y, pan);
            }
            // An 80-frame triangle: the same lateral pan every run
            const int i = benchFrame - 1;
            const int offset = i % 80 < 40 ? (i % 40) * 4 : (40 - i % 40) * 4;
            main->savedViewPos = benchBase + ScreenCoordsXY(pan ? vp->zoom.ApplyTo(offset - 80) : 0, 0);
            gBenchTime = 100.0 + i / 60.0;
            gBenchDrew = 0;
            gBenchImages = 0;
            gBenchPaintMs = 0.0;
            _drawingEngine->BeginDraw();
            _painter->Paint(*_drawingEngine);
            _drawingEngine->EndDraw();
            const double ms = gBenchPaintMs;
            if (i >= warmup)
                std::printf("CS3D_BENCH_FRAME,%.6f,%d,%d\n", ms, gBenchDrew, gBenchImages);
            if (i + 1 >= warmup + samples)
            {
                std::printf("CS3D_BENCH_DONE\n");
                std::fflush(stdout);
                std::_Exit(0);
            }
        }
