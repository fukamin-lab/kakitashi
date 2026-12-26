# 録画に使う Windows の機能

2026-12-26。Windows SDK 10.0.26100.0 のヘッダーとシステムライブラリを使用。Windows の部品は同梱しない。ソースは本プロジェクトで実装。新しい crate、外部コーデック、外部実行ファイルの配布はない。

- Media Foundation の [断片化 MP4](https://learn.microsoft.com/windows/win32/api/mfidl/nf-mfidl-mfcreatefmpeg4mediasink) と [Sink Writer](https://learn.microsoft.com/windows/win32/medfound/tutorial--using-the-sink-writer-to-encode-video)。mfapi.h、mfidl.h、mfreadwrite.h、codecapi.h。
- WASAPI の [パケットの時刻](https://learn.microsoft.com/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer)。audioclient.h、mmdeviceapi.h。
- Desktop Duplication（dxgi1_2.h、d3d11.h）、GDI と Win32 のウィンドウ・シェル API（wtsapi32.h、shellapi.h、shobjidl.h）。設計時の参照先と実測条件は docs/recording-design.md。
