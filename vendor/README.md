# HashLib4CPP

The included headers come from [ron4fun/HashLib4CPP at 6ee79df](https://github.com/ron4fun/HashLib4CPP/tree/6ee79df6683b2e9b710cb4fb397389a597e75a9d), distributed under the [MIT license](HashLib4CPP/LICENSE). Only the dependencies of Grindahl-256/512, RadioGatun-32/64 and Panama are included. The compatibility bridge uses the upstream empty-input test vectors. Other hashing libraries are pinned in Cargo.lock.

## webview2-rs

The registry packages omit the upstream license file. [The included MIT text](webview2-rs-LICENSE) matches both [webview2-com and webview2-com-sys 0.39.1](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE) and [webview2-com-macros 0.8.1](https://github.com/wravery/webview2-rs/blob/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE). The preview tool checks the revisions and license digest. Microsoft WebView2 SDK and loader terms require separate review.

## Microsoft WebView2 loader

The MSVC target of `webview2-com-sys` selects the x64 static loader. The accompanying DLL reports 1.0.3800.47. The [SDK license](WebView2-SDK-LICENSE) and [third-party notices](WebView2-SDK-NOTICE) are the original LICENSE.txt and NOTICE.txt from [Microsoft.Web.WebView2 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47). The packaging tool compares the static library and both notice files against the SDK package digests. Review a mismatch before updating a pin. The separately installed WebView2 Runtime is outside the preview archive.
