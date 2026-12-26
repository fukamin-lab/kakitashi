# OCR の手書き定義（2026-12-26、D3）

対象は crates/app/src/ocr/winrt.rs。Windows 付属の RuntimeObject.lib を介して
その PC の標準 OCR を呼ぶ。ライブラリー、モデル、生成バインディングの同梱なし。
Windows SDK 10.0.26100.0 の roapi.h、winstring.h、inspectable.h、asyncinfo.h
および手元の Microsoft windows-rs windows 0.101.0（MIT OR Apache-2.0）の
下記メタデータ投影で、インターフェース識別子・型・宣言順を照合した。
定義と所有権管理は自作。投影の実装の転用なし。既存の windows-sys の GUID を使用。

- Windows/Globalization/mod.rs — ILanguageFactory
- Windows/Media/Ocr/mod.rs — IOcrEngineStatics、IOcrEngine、IOcrResult、IOcrLine、IOcrWord
- Windows/Storage/Streams/mod.rs — IDataWriter の WriteBytes、DetachBuffer
- Windows/Graphics/Imaging/mod.rs — ISoftwareBitmapStatics、BitmapPixelFormat.Gray8
- windows-future と windows-collections の IAsyncOperation、IVectorView。先頭の
  IUnknown 3 スロットと IInspectable 3 スロットの後に各メソッドを数える。
  IAsyncInfo は QueryInterface で取得し、返された参照と HSTRING は各 1 回解放する。

参照先 https://github.com/microsoft/windows-rs と Windows SDK（ローカル）。
照合試験は spikes/g2d-ocr/worker_check.py。
