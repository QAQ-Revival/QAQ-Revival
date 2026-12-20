# QAQR 桌面 IPC 契约

`app/src/shared/ipc/contract.cjs` 汇总按业务拆分的声明。主窗口从中生成 `window.api`，悬浮窗和侧栏共用 `window.overlayApi`。只有具名方法可供页面调用。选取本地文件路径的 `getPathForFile` 由预加载脚本直接处理。

## 增加请求

在相应业务文件选择 `main`、`overlay` 或 `both`，并在原有主进程服务里注册同名频道。下列写法分别表示零个参数、一个原样传递的参数、一个由多个字段组成的对象和两个位置参数。

```js
main("gameList", "game:list"),
main("gameSwitch", "game:switch", pass),
main("gameUpdate", "game:update", (gameId, updates) => ({ gameId, updates })),
main("gameSelectFolder", "game:select-folder", pair((title, options) => [title, options || {}])),
```

数组本身可作为一个参数。只有接收端分别读取两个位置参数时才用 `pair`。两个窗口共用频道时，`both` 的第四、五个参数可以分别指定悬浮窗的方法名和映射函数。例如 `get-mod-details` 在悬浮窗中始终使用当前游戏。

主进程的 `registerContract` 在同步注册期间核对 `handle` 和 `on`，结束时恢复 Electron 原方法。来自渲染进程的请求按发送窗口、主帧和参数个数检查。原事件、返回值和异常继续交给业务处理器处理。业务层的权限校验、字段校验和用户确认仍需保留。不要将路径、令牌或窗口身份从页面直接用作授权依据。

## 订阅和单向消息

`push("onJobsChanged", "jobs:changed")` 默认只在主窗口订阅。第三个参数可指定 `"overlay"` 或 `"both"`。默认传递一个值，无数据通知使用 `() => []`。需要按任务筛选时，第四个参数可返回回调参数数组，返回 `null` 则忽略当次消息。订阅会返回只移除本次监听的清理函数。推送和请求按方向独立，例如 `jobs:log` 同时用于查询和推送。

原生拖放属于窗口生命周期。预加载脚本收到就绪通知后，同步发送拖动开始、异步发送结束。主进程在创建窗口时安装监听，关闭时移除。旧版 `select-efmi-path` 和 `notify-overlay-mods-changed` 仅保留接收端。

## 验证

- `tests/ipc-contract.test.cjs` 加载真实预加载入口，以模拟 IPC 验证参数、窗口隔离、事件过滤和单独退订。还核对主进程发送位置、动态广播、可静态识别的解构参数和拖放监听。
- `tests/main-structure.test.cjs` 用隔离配置核对应用实际注册的处理器，包括按来源或组件动态生成的频道。
- `tests/loader-capabilities.test.cjs` 验证加载器查询、开关与快捷键的实际处理器映射。

新增可选字段、默认值、过滤或跨窗口差异时，补一个输入和期望参数的例子。透传对象的业务语义需要相应服务的专项测试覆盖。
