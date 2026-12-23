# DeskBox · 桌面百宝箱

常驻 Windows 托盘的小工具合集，集成截图贴片、鼠标框选、护眼提醒、内存清理和任务栏监控。

[下载 v0.1.1](https://github.com/CooperLawGit/DeskBox/releases/tag/v0.1.1) · [x64](https://github.com/CooperLawGit/DeskBox/releases/download/v0.1.1/DeskBox-x64.exe) · [x32](https://github.com/CooperLawGit/DeskBox/releases/download/v0.1.1/DeskBox-x32.exe)

下载对应系统架构的 EXE，双击即可运行。设置保存在 `%LOCALAPPDATA%\DeskBox\settings.json`。

单击托盘图标打开设置，右键打开快捷菜单。右上角的显示器、太阳和月亮分别表示跟随系统、浅色和深色。点击图标预览，保存后生效。

## 鼠标选框

默认按住 `Ctrl` 和鼠标侧键 5 移动指针画框，松开侧键后渐隐。左右键和中键保持原有行为。每次从五色中随机选择一种。

在「常规 → 鼠标选框」选择侧键 4（通常为后退）或侧键 5（通常为前进），可搭配 Ctrl、Alt、Shift。只在修饰键完全匹配时占用该侧键。不勾选修饰键会占用单按侧键的功能。

选择「键盘组合」后，在输入框按下组合键或单独的功能键，保存后按住快捷键移动指针即可画框，无需按鼠标。此模式不安装鼠标钩子。保存时检查 DeskBox 内部重复和 Windows 全局快捷键占用。应用内部快捷键和鼠标驱动宏无法自动检测，请避开常用绑定。

## 任务栏与内存清理

“任务栏显示”可选性能监控（双击读数清理）、清理胶囊（单击清理）或不显示。后两种模式停止性能采样。默认不显示。所有模式都能右键托盘图标选择“清理内存”，点击“显示样式”可调整字体、颜色、位置和网速格式。

“内存清理”支持关闭快捷键、双击 Ctrl 或自定义组合键。选择“自定义”，点入输入框后按下组合键（预填 `Ctrl+Shift+M`），保存时会检查冲突。设置窗口打开时暂停全局快捷键，取消后恢复。

DeskBox 在后台修剪当前会话进程工作集，跳过前台应用和本程序。浮动提示显示成功处理的进程数，系统可用内存净增至少 1 MB 时同时显示增量。其他应用也会影响该数值，重新访问应用后内存占用可能回升。

## 截图与贴片

默认按 `Ctrl+1` 截图。单击截窗口，拖动截区域。短边不超过 24 像素时跳过边缘吸附，水平或垂直拖动可截单像素细条。贴片初始显示比例为 100%，按住 Ctrl 滚轮缩放，双击切换 50×50 预览。复制和保存使用原图像素尺寸。

选中贴片后按 `Ctrl+C` 复制，或按 `Ctrl+X` 剪切，也可通过贴片右键菜单操作。剪切成功才会将贴片移入回收站。截图边框和尺寸提示只在选择时显示，不会写入图片。

宽、高均至少 100 px 的可见顶层窗口支持悬停选中和边缘吸附，吸附距离为 12 px。鼠标旁的 8 倍放大镜显示屏幕坐标和十六进制色值，按 `Alt` 可切换显示。圆点用于标记角点和中点，松开鼠标直接生成贴片。

## 本地构建

在安装了 Rust stable MSVC、Visual Studio C++ 生成工具和 Windows SDK 的环境下构建。

```powershell
rustup target add i686-pc-windows-msvc
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
cargo build --release --locked --target i686-pc-windows-msvc
```

64 位程序位于 `target\release\DeskBox.exe`，32 位程序位于 `target\i686-pc-windows-msvc\release\DeskBox.exe`。
