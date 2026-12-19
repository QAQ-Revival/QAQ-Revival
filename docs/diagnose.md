# QAQR 离线诊断 CLI

在 QaQManager 工作区根目录运行 `tools/diagnose.cjs`，用 `--install` 指向含有 `QAQ-Revival.exe` 的安装目录。脚本使用工作区的源码和 `app/node_modules`，只把待查安装当作数据读取。无需启动管理器或游戏。

## 运行

有 Node.js 的环境可以直接运行下面的命令。只需要其中一条。

```powershell
node tools/diagnose.cjs --install 'D:\QAQ-Revival'
node tools/diagnose.cjs --install 'D:\QAQ-Revival' --json
node tools/diagnose.cjs --install 'D:\QAQ-Revival' --export '.\diagnosis.zip'
```

只有工作区缓存的 Electron 时，可在 PowerShell 里用它的 Node 模式。以下示例用临时文件接收标准输出，结束后只清理该临时文件，并恢复当前会话的运行模式。

```powershell
$electron = (Resolve-Path -LiteralPath '.cache\electron-44.6.0-win32-x64\electron.exe').Path
$arguments = 'tools/diagnose.cjs --install "D:\QAQ-Revival" --json'
$previous = $env:ELECTRON_RUN_AS_NODE
$output = New-TemporaryFile
try {
    $env:ELECTRON_RUN_AS_NODE = '1'
    $process = Start-Process -FilePath $electron -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru -RedirectStandardOutput $output.FullName
    Get-Content -LiteralPath $output.FullName -Encoding UTF8 -Raw
    "退出码 $($process.ExitCode)"
} finally {
    $env:ELECTRON_RUN_AS_NODE = $previous
    Remove-Item -LiteralPath $output.FullName
}
```

| 选项 | 用途 |
| --- | --- |
| `--install <目录>` | 必填。标识待查安装。 |
| `--data-dir <目录>` | 加载器数据根目录。省略时依次取 `QAQR_DATA_DIR`、安装目录下的 `data`。 |
| `--user-data <目录>` | 存放 `config.json` 的目录。省略时依次取 `QAQR_USER_DATA`、旧变量 `QAQM_USER_DATA`、`%APPDATA%\QAQ-Revival`。 |
| `--json` | 标准输出为单个 JSON 对象，默认输出简体中文文本。 |
| `--export <文件.zip>` | 另存脱敏诊断包，可与 `--json` 同用。父目录须已存在，目标文件必须是新文件。 |
| `--help` | 查看用法。 |

检查另一份安装或隔离样本时，建议同时指定三个目录，避免混用当前用户的配置。路径可相对工作区填写，含空格的路径要加引号。请使用本地实际目录，网络路径、设备路径和符号链接会被拒绝或标为未知。

退出码 `0` 表示成功生成报告，报告仍可能含有待处理项目。`1` 表示安装目录无法访问、报告生成失败或导出失败。`2` 表示参数无效。使用 `--json` 时，失败返回含 `error` 的对象。

## 如何读报告

- `manager` 读取安装版应用清单版本并检查程序和主进程文件。`games` 只列内置游戏、主加载器和按本地配置推导的启动方式。旧的终末地配置沿用 EFMI，关闭主加载器时显示 `DIRECT`，EFF 开关独立。
- `components` 列本地选中的组件包。注册表中的包沿用管理器的校验和选择规则，在可用包中取较新版本，同版本优先内置。明日方舟工具和 XXMI 安装器只校验清单和入口文件。未编号的组件只显示可确认的短提交号。
- `loaders` 分开报告安装证据 `installed`、配置开关 `enabled` 和磁盘版本 `version`。只有一个主加载器的游戏按管理器规则始终选中它。XXMI 优先看启动器配置的导入器目录，未配置时同时给出默认目录的文件状态和 `configured`。NEMI 只检查配置的启动文件。鸣潮 DX12 单独检查 ReShade 和插件。
- `loaders.efmr` 的 `packageVersion` 来自选中的包，`version` 来自活动目录的 EFMR DLL。`versionMatchesPackage` 比较版本号，`runtimeMatchesPackage` 和 `loaderMatchesPackage` 分别校验 DLL 和启动器。两份文件及版本都相符时才给磁盘构建标注包的短提交号。`lastLog` 和 `lastLaunch` 仅代表历史记录。
- `findings` 每项有问题代码 `code`、对象 `target` 和排查建议 `advice`。例如包比磁盘 DLL 新时，先按磁盘版本判断功能，再根据建议在关闭游戏后同步组件。更换 DLL 后要重启游戏。
- `offline: true` 表示未查询在线更新、显卡、游戏进程或控制管道。`null` 表示证据不足。文件存在、版本满足和开关开启都不能证明功能已在游戏内生效。

默认不写文件。导出复用管理器诊断包生成器和脱敏规则，ZIP 只含 `summary.json` 与 `diagnosis.json`。只提取已知字段，EFMR 日志只解析开头第一行的版本和构建号。不会附带原始日志、配置、凭据、个人路径、Mod、数据库或其他文件副本。组件校验可能读取本地组件包文件，不扫描 Mod 库和游戏资源库。

## 能力矩阵复用

主进程可直接调用 `app/src/main/system/diagnostic-capabilities.cjs` 的 `loaderCapabilities(id, evidence)`。该函数不读磁盘。EFMR 和 EFF 传入实际运行库的 `{ version }`，明日方舟传入工具清单的 `{ protocols: manifest.capabilities }`，XXMI 各导入器传入 `{ activityChannel }`。返回的每行包含功能 `id`、`minimumVersion` 或 `protocol`，以及三态的 `supported`。例如 EFMR 1.1.0.253 满足控制管道要求，景深从 1.1.0.254 开始支持。

需要完整离线快照时，用 `app/src/main/system/diagnostic-report.cjs` 的 `inspectInstallation({ installRoot, dataRoot, userData })`，传入本地绝对目录。返回 `schemaVersion: 1` 的可序列化对象，`loaders[id].capabilities` 使用同一行结构。该接口会同步校验组件包，应按需调用。主进程返回的 `findings` 只有代码和对象，中文建议由 CLI 添加。
