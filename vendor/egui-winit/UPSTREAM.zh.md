# egui-winit 本地补丁

[English](UPSTREAM.md) | 简体中文

上游：https://github.com/emilk/egui/tree/6f15dc0e16b26edce1fc2a05212eaf7e749c1d05/crates/egui-winit

版本：0.35.0；registry 归档 SHA-256：`9ea6bf3608db949588b95b8b341ee358d0c3f95cf4dc3f53d8d76717edee87db`。

许可：MIT OR Apache-2.0；包含两种上游许可证原文。

剪贴板没有文本时仍保留 `Event::Paste` 请求，使原生终端控件可让前台 CLI 处理图片粘贴。文本粘贴仍将 CRLF 标准化。此补丁不写入或持久化剪贴板内容。

Windows 按物理像素下的光标矩形定位输入法候选窗。光标位置或尺寸变化、开始组字时刷新原生定位，收到组字结束后用空组字事件清理控件中的未提交文本。

Windows 创建任务栏可见窗口时，将配置的图标同时设为原生任务栏图标。更新窗口图标的命令同步修改标题栏和任务栏图标。

规范化的 manifest 包含本地许可证文件以便再分发。`Cargo.toml.orig` 是未更改的上游 manifest。
