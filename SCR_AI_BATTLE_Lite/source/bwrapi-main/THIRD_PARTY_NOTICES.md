# Third-Party Notices

This file lists, by name, version and license, the external components included in `bwrapi.dll` and `bwrapi-inject.exe`, as the distributions of BWRAPI carry them (the Python wheel `bwrapi`, the NuGet package `BwrApi.Client`, the zips `bwrapi-windows.zip` and `bwrapi-bwapi-windows.zip`).
The code of this repository is licensed under the root `LICENSE` (MIT).

## Rust components (bwrapi.dll)

Versions are from `Cargo.lock`; licenses are the expressions each crate declares, copied as is. `bwrapi.dll` and `bwrapi-inject.exe` link the C runtime statically, so they need no Visual C++ Redistributable.

MIT OR Apache-2.0:

- windows-sys 0.52.0
- windows-targets 0.52.6
- windows_x86_64_msvc 0.52.6 (x64 `bwrapi.dll`)
- windows_i686_msvc 0.52.6 (x86 `bwrapi.dll`)
- The Rust standard library, linked statically into `bwrapi.dll` and `bwrapi-inject.exe`: https://github.com/rust-lang/rust (`LICENSE-MIT`, `LICENSE-APACHE` and the `COPYRIGHT` file with the notices of the components it bundles)

The four `windows` crates above each carry the same notice below. `bwrapi.dll` uses them under the MIT license:

```
    MIT License

    Copyright (c) Microsoft Corporation.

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
