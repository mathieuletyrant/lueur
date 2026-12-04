# Changelog

## [0.23.2](https://github.com/mathieuletyrant/lueur/compare/v0.23.1...v0.23.2) (2026-12-04)


### 🐛 Fixes

* counterexamples found by property tests, faster Track loading ([#44](https://github.com/mathieuletyrant/lueur/issues/44)) ([3c3744c](https://github.com/mathieuletyrant/lueur/commit/3c3744c337a3299601d597a254de1bbd2a54846e))

## [0.23.1](https://github.com/mathieuletyrant/lueur/compare/v0.23.0...v0.23.1) (2026-11-17)


### 🐛 Fixes

* tone-map HDR10 videos at Analysis ([#41](https://github.com/mathieuletyrant/lueur/issues/41)) ([53d93fc](https://github.com/mathieuletyrant/lueur/commit/53d93fce0f1b9880d5053618a57eb5472f5eac38))

## [0.23.0](https://github.com/mathieuletyrant/lueur/compare/v0.22.0...v0.23.0) (2026-11-15)


### ✨ Features

* **look:** flash guard and black threshold ([55a9e8c](https://github.com/mathieuletyrant/lueur/commit/55a9e8c2b192db146fb5436ca51be0b81314a8dd)), closes [#28](https://github.com/mathieuletyrant/lueur/issues/28)

## [0.22.0](https://github.com/mathieuletyrant/lueur/compare/v0.21.0...v0.22.0) (2026-11-15)


### ✨ Features

* **look:** cut fade, so cuts fade softly while the lights follow the picture ([8d00405](https://github.com/mathieuletyrant/lueur/commit/8d0040592bce5f1ef03b2087697e53548810e16e))


### 🐛 Fixes

* **player:** read a film's Track away from the frame loop ([fbcd44e](https://github.com/mathieuletyrant/lueur/commit/fbcd44e7705b7a448398045653c43176a2c27e2e))
* **sync:** follow the mean of recent reports, not each one ([825089d](https://github.com/mathieuletyrant/lueur/commit/825089d8082af46ad05f3aceeedb40e956610fde))

## [0.21.0](https://github.com/mathieuletyrant/lueur/compare/v0.20.0...v0.21.0) (2026-11-15)


### ✨ Features

* **web:** set up the WLED Strip from Settings ([d626ca0](https://github.com/mathieuletyrant/lueur/commit/d626ca081b5116411bc2d7cc167c5ae7883cd36c)), closes [#31](https://github.com/mathieuletyrant/lueur/issues/31)

## [0.20.0](https://github.com/mathieuletyrant/lueur/compare/v0.19.0...v0.20.0) (2026-11-15)


### ✨ Features

* **track:** finer Edges at 24 fps, so a Strip follows the picture ([b3f7e42](https://github.com/mathieuletyrant/lueur/commit/b3f7e42b7d8c961a0a684691d2285a4aed645a79))

## [0.19.0](https://github.com/mathieuletyrant/lueur/compare/v0.18.0...v0.19.0) (2026-11-15)


### ✨ Features

* **lights:** WLED output over DDP ([7e3db3b](https://github.com/mathieuletyrant/lueur/commit/7e3db3b855b9ff77e1ceead57eefedbe0a292eb0)), closes [#31](https://github.com/mathieuletyrant/lueur/issues/31)

## [0.18.0](https://github.com/mathieuletyrant/lueur/compare/v0.17.0...v0.18.0) (2026-11-03)


### ✨ Features

* **player:** diagnostics in the logs while a film plays ([#26](https://github.com/mathieuletyrant/lueur/issues/26)) ([8d6117a](https://github.com/mathieuletyrant/lueur/commit/8d6117a62610c873bfa953ba300d08077ca61280))

## [0.17.0](https://github.com/mathieuletyrant/lueur/compare/v0.16.1...v0.17.0) (2026-11-02)


### ✨ Features

* **sync:** calibration clip to set the sync offset by eye ([03cf037](https://github.com/mathieuletyrant/lueur/commit/03cf037a1eaabad04ac2af55190a299ef6f3f3ec)), closes [#24](https://github.com/mathieuletyrant/lueur/issues/24)

## [0.16.1](https://github.com/mathieuletyrant/lueur/compare/v0.16.0...v0.16.1) (2026-11-02)


### 🐛 Fixes

* **player:** a session first seen paused leaves the lights off ([247473a](https://github.com/mathieuletyrant/lueur/commit/247473af02287fbe0a12f64b32fefa7b4e24737d))

## [0.16.0](https://github.com/mathieuletyrant/lueur/compare/v0.15.0...v0.16.0) (2026-11-02)


### ✨ Features

* **lights:** pause switch, films leave the lights alone while off ([dd2ca2f](https://github.com/mathieuletyrant/lueur/commit/dd2ca2f754c91978911b8b7163e6b8694ed872d7))

## [0.15.0](https://github.com/mathieuletyrant/lueur/compare/v0.14.2...v0.15.0) (2026-11-02)


### ✨ Features

* **look:** intensity presets, from Subtle to Intense ([902ddcd](https://github.com/mathieuletyrant/lueur/commit/902ddcd7b50747d6db02119be7773aa4268120e2))

## [0.14.2](https://github.com/mathieuletyrant/lueur/compare/v0.14.1...v0.14.2) (2026-11-02)


### 🐛 Fixes

* **web:** the area view as an ambilight, without hard-edged glows ([2ac87f9](https://github.com/mathieuletyrant/lueur/commit/2ac87f94fdcd83fac643a4fc39874ec5ff7a6930))

## [0.14.1](https://github.com/mathieuletyrant/lueur/compare/v0.14.0...v0.14.1) (2026-11-02)


### 🐛 Fixes

* **web:** no sideways scrolling from the ambilight glow on narrow windows ([f471f65](https://github.com/mathieuletyrant/lueur/commit/f471f658055392f6ecb68c4951d7c97b269d761e))
* **web:** readable film titles and queue line on phones ([5ee3249](https://github.com/mathieuletyrant/lueur/commit/5ee324978fd87272ef3ee7cc4988118ca72880ff))

## [0.14.0](https://github.com/mathieuletyrant/lueur/compare/v0.13.2...v0.14.0) (2026-11-02)


### ✨ Features

* **web:** cinema look: the playing film's frame in scope format, ambilight glow, film stills, serif titles, grain ([3d12565](https://github.com/mathieuletyrant/lueur/commit/3d1256516b637925bf99ce2e44ad1ae9edaf0866))
* **web:** installable as an app (manifest, home screen icons) ([b236cd4](https://github.com/mathieuletyrant/lueur/commit/b236cd46c37ea96d124e281fb07a2883ccb5299c))


### 🐛 Fixes

* **web:** lockfile for the Instrument Serif font ([2acdd61](https://github.com/mathieuletyrant/lueur/commit/2acdd61bcf47360aebd9f819b00801120b9022a2))

## [0.13.2](https://github.com/mathieuletyrant/lueur/compare/v0.13.1...v0.13.2) (2026-11-02)


### 🐛 Fixes

* **web:** reserve the scrollbar's room so pages don't shift sideways ([bc94203](https://github.com/mathieuletyrant/lueur/commit/bc94203cc343ee1858158dafd0c44b195e480376))

## [0.13.1](https://github.com/mathieuletyrant/lueur/compare/v0.13.0...v0.13.1) (2026-11-02)


### 🐛 Fixes

* **lights:** one owner for the Area's stream ([ddc42b7](https://github.com/mathieuletyrant/lueur/commit/ddc42b7a7e5d83cb31a7cc086000f17e64e102a0))
* **sync:** one PlaybackClock module; resuming never adds the pause ([7a855d3](https://github.com/mathieuletyrant/lueur/commit/7a855d36fe5e810c5a631bc191d6eaf6761398b4))

## [0.13.0](https://github.com/mathieuletyrant/lueur/compare/v0.12.0...v0.13.0) (2026-11-02)


### ✨ Features

* **web:** top navigation bar and a single status pill next to the logo ([f5896b8](https://github.com/mathieuletyrant/lueur/commit/f5896b88842de808badf7f2ff5099bff30e23b8c))

## [0.12.0](https://github.com/mathieuletyrant/lueur/compare/v0.11.0...v0.12.0) (2026-11-02)


### ✨ Features

* **look:** auto exposure, warm greys and film barcodes ([db04db4](https://github.com/mathieuletyrant/lueur/commit/db04db438667acf0049232337ca1fba30ac62ac7))
* **web:** barcodes, exposure and warm greys; clearer sync settings ([cde308f](https://github.com/mathieuletyrant/lueur/commit/cde308f9820881b6792d7d395dd851e4a5620468))

## [0.11.0](https://github.com/mathieuletyrant/lueur/compare/v0.10.0...v0.11.0) (2026-11-02)


### ✨ Features

* **web:** analysis settings move to Settings, Library keeps the content ([f59a65f](https://github.com/mathieuletyrant/lueur/commit/f59a65fc1fb765b21f822fb124615fb4cce3b024))

## [0.10.0](https://github.com/mathieuletyrant/lueur/compare/v0.9.0...v0.10.0) (2026-11-02)


### ✨ Features

* **analysis:** speed preference and analysis hours ([91b8aae](https://github.com/mathieuletyrant/lueur/commit/91b8aae194db9baa75006f9c819d7527bb3f60f1))

## [0.9.0](https://github.com/mathieuletyrant/lueur/compare/v0.8.1...v0.9.0) (2026-11-02)


### ✨ Features

* **sync:** centered smoothing, learned report delay, tunable clock ([2cfdf3f](https://github.com/mathieuletyrant/lueur/commit/2cfdf3f1888b681f29a90d13d1d0876a98cbfc2d))
* **web:** bottom tab bar on mobile, safe areas for the iPhone home screen ([c42fbf0](https://github.com/mathieuletyrant/lueur/commit/c42fbf05feda51d025387443293e1c0babb99dbf))

## [0.8.1](https://github.com/mathieuletyrant/lueur/compare/v0.8.0...v0.8.1) (2026-11-02)


### ⚡ Performance

* **analyze:** skip non-reference frames when decoding ([480ce46](https://github.com/mathieuletyrant/lueur/commit/480ce468891c17b0c1c6e77987a9805c742a3c5d))

## [0.8.0](https://github.com/mathieuletyrant/lueur/compare/v0.7.0...v0.8.0) (2026-11-02)


### ✨ Features

* **jellyfin:** follow playback through Jellyfin's WebSocket ([5f9b3d9](https://github.com/mathieuletyrant/lueur/commit/5f9b3d941eacca143ac4b1ff10dc792ab5ee0302))
* skip trailers, samples and extras with editable keywords ([c040a69](https://github.com/mathieuletyrant/lueur/commit/c040a69c5f2e40e2cb5a395f12e9d05c8a3585d5))

## [0.7.0](https://github.com/mathieuletyrant/lueur/compare/v0.6.0...v0.7.0) (2026-11-02)


### ✨ Features

* **web:** sync offset on the Now page, with ±0.1 s buttons, out of Look ([fa337ef](https://github.com/mathieuletyrant/lueur/commit/fa337ef9347a29d9f3946ab9388b9c15c367593b))


### 🐛 Fixes

* **jellyfin:** extrapolate the position from when the report changed ([88ed7c6](https://github.com/mathieuletyrant/lueur/commit/88ed7c69e8ac7171fe7c641338a86869ad87777a))
* **look:** sync offset up to ±10 s ([25351f2](https://github.com/mathieuletyrant/lueur/commit/25351f2b188c83aad396ca1ffeeefa0c2fe980da))
* **web:** draw lights where they read the screen, around the TV instead of over it ([f9c0320](https://github.com/mathieuletyrant/lueur/commit/f9c0320ffd05f07f03fb7f92cb70ddd4adc163e3))

## [0.6.0](https://github.com/mathieuletyrant/lueur/compare/v0.5.0...v0.6.0) (2026-11-02)


### ✨ Features

* **server:** extract a frame of a video and hold it on the lights ([658b1f4](https://github.com/mathieuletyrant/lueur/commit/658b1f4fa84f95dc5983b76966314c25775a0294))
* **web:** test the Look on a frame of a film, held on the lights ([1b04031](https://github.com/mathieuletyrant/lueur/commit/1b04031b16ed68149d487b186e10508bd1048e94))

## [0.5.0](https://github.com/mathieuletyrant/lueur/compare/v0.4.0...v0.5.0) (2026-11-02)


### ✨ Features

* **web:** GPU / CPU badge on running analyses ([dd3b1f2](https://github.com/mathieuletyrant/lueur/commit/dd3b1f2696354b86ba0561fb69b449ddac3ddf26))


### 🐛 Fixes

* **analyze:** decode AV1 on the GPU, run ffmpeg at the lowest priority ([e714ce3](https://github.com/mathieuletyrant/lueur/commit/e714ce32456c59f1699dd04f6cc34e627cef144f))

## [0.4.0](https://github.com/mathieuletyrant/lueur/compare/v0.3.0...v0.4.0) (2026-11-02)


### ✨ Features

* **look:** spread and fit to area settings, applied live ([075e863](https://github.com/mathieuletyrant/lueur/commit/075e86307ebb6571fd48a170f74cf5eb80e0cc8a))
* **server:** auto scan, orphan track cleanup, track picked up during playback ([eedf435](https://github.com/mathieuletyrant/lueur/commit/eedf435b20ce52358cbf3ffa7f536828fd0fa37d))
* **web:** Automation card in Library, Analyze missing, reordered page ([b19082e](https://github.com/mathieuletyrant/lueur/commit/b19082e22fb849f5dad79e6394af7995f4d5ccf9))


### 🐛 Fixes

* **player:** stretch channel positions to the area and sample near each edge ([388efed](https://github.com/mathieuletyrant/lueur/commit/388efeda178d61b66a1a02783eaa24ac328e74f6))

## [0.3.0](https://github.com/mathieuletyrant/lueur/compare/v0.2.0...v0.3.0) (2026-11-02)


### ✨ Features

* **server:** stop the scan, analyze one video next, blink one light ([6b2ab15](https://github.com/mathieuletyrant/lueur/commit/6b2ab15d01432b30d022d80184ec09eebcdc3937))
* **web:** stop button, searchable films and episodes list, clickable lights in the area view ([ae523d7](https://github.com/mathieuletyrant/lueur/commit/ae523d7c644eb8126fb8caca08d5f96d85bb0e3d))


### 🐛 Fixes

* **jellyfin:** list known devices from /Devices, /Sessions only has connected ones ([cf23705](https://github.com/mathieuletyrant/lueur/commit/cf237051608e88b213836ccfb26a2a920c54c600))

## [0.2.0](https://github.com/mathieuletyrant/lueur/compare/v0.1.0...v0.2.0) (2026-11-02)


### ✨ Features

* **server:** add `lueur serve` with an HTTP API, analysis queue and live status ([bb25d98](https://github.com/mathieuletyrant/lueur/commit/bb25d98af4b15603e8ca0255e1be353290a849e3))
* **web:** add the React UI (Now, Library, Look, Setup) ([a3ed6ad](https://github.com/mathieuletyrant/lueur/commit/a3ed6ad9febcf40d2371f35d8e0562a1a7770d1a))
