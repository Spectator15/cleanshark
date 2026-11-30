# Third-party notices

## Protocol documentation

cleanshark's headset protocol was reimplemented from the documentation in
[justik13/razer-blackshark-v2-hyperspeed-webhid](https://github.com/justik13/razer-blackshark-v2-hyperspeed-webhid).
No source files were copied. Its licence notice is retained here:

```text
MIT License

Copyright (c) 2026 justik13

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Cross-checked against [openrazer PR #2974](https://github.com/openrazer/openrazer/pull/2974)
(GPL-2.0-or-later). It was read for protocol facts and hardware validation results only; no code was used.

## Font

Space Grotesk, Copyright 2020 The Space Grotesk Project Authors
(https://github.com/floriankarsten/space-grotesk), licensed under the SIL Open Font
License 1.1. The full licence is in [assets/fonts/OFL.txt](assets/fonts/OFL.txt).

## Rust crates

The exe statically links these crates. Each is used under one of its listed licences:

| Crate | Licence |
| --- | --- |
| egui, epaint, emath | MIT OR Apache-2.0 |
| egui_software_backend | MIT OR Apache-2.0 |
| egui-winit, softbuffer | MIT OR Apache-2.0 |
| winit | Apache-2.0 (https://www.apache.org/licenses/LICENSE-2.0) |
| hidapi | MIT |
| zip | MIT |
| roxmltree, flate2, crc32fast | MIT OR Apache-2.0 |
| miniz_oxide | MIT OR Zlib OR Apache-2.0 |
| fontdue | MIT OR Apache-2.0 OR Zlib |
| windows, windows-sys | MIT OR Apache-2.0 |

`cargo tree` lists the full dependency graph.
