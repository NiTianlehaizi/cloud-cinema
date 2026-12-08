# 外部云盘插件协议规范（`provider-plugin-sdk` v1.0）

本文档定义了 MIT 主程序（`cloud-core` / `cloud-bridge` / Tauri 桌面端）与外部独立进程网盘插件（例如以 AGPL-3.0 协议移植自 `YunX-Desktop` 的 `providers-extra` 进程）之间的标准本地 HTTP + JSON 通信协议。

---

## 一、设计目的与开源协议隔离原则

- 主程序采用 **MIT License**，内置夸克、115、OpenList/WebDAV、本地/STRM。
- 如需直接使用第三方 **AGPL-3.0** 项目的网盘驱动代码（如 UC、123、139、迅雷、光鸭、蓝奏等），可通过实现本协议将它们封装为一个独立的轻量可执行文件（如 `providers-extra.exe`）。
- 两者作为**完全独立的操作系统进程**运行，仅通过本机回环 HTTP（`127.0.0.1`）交换 JSON 数据，不静态或动态链接、不共享内存数据结构，从而确保主程序的 MIT 协议纯净与扩展包的 AGPL-3.0 合规。

---

## 二、安全与鉴权约定

- 外部插件进程仅监听 `127.0.0.1:<port>`。
- 主程序拉起插件时传入随机生成的会话令牌，所有请求均须携带 HTTP Header：
  ```http
  Authorization: Bearer <per-session-token>
  ```
- 结构定义详见：[crates/provider-plugin-sdk/src/lib.rs](../cloud-cinema/crates/provider-plugin-sdk/src/lib.rs)。

---

## 三、4 个标准 HTTP JSON 端点

### 1. 健康检查与能力声明：`GET /provider/health`
返回插件支持的网盘 ID 列表及协议声明：
```json
{
  "protocol_version": "1.0",
  "plugin_name": "providers-extra",
  "plugin_version": "0.1.0",
  "license": "AGPL-3.0",
  "providers": ["uc", "123", "139", "xunlei", "guangya"]
}
```

### 2. 登录与凭据校验：`POST /provider/auth`
支持 4 种 `action`：`check_status`、`start_qr_login`、`poll_qr_login`、`password_login`。

**请求示例（校验现有凭据）：**
```json
{
  "provider": "123",
  "account_id": "acc_123_1",
  "action": "check_status",
  "credential": "<jwt_or_cookie>"
}
```

**响应示例：**
```json
{
  "status": "ok",
  "message": "valid",
  "nickname": "123User",
  "updated_credential": "<refreshed_jwt_if_rotated>",
  "qr_url": null,
  "session_token": null,
  "total_bytes": 2000000000000,
  "used_bytes": 500000000
}
```

### 3. 目录列举：`POST /provider/list`
**请求：**
```json
{
  "provider": "123",
  "account_id": "acc_123_1",
  "credential": "<jwt_or_cookie>",
  "node_id": "0"
}
```

**响应：**
```json
{
  "entries": [
    {
      "provider": "123",
      "account_id": "acc_123_1",
      "node_id": "f123",
      "pick_code": null,
      "name": "Anime.S01E01.mkv",
      "path": "/Anime/Anime.S01E01.mkv",
      "size": 1500000000,
      "is_dir": false,
      "updated_at_ms": 1700000000000
    }
  ],
  "updated_credential": null
}
```

### 4. 解析播放直链与请求头：`POST /provider/resolve`
**请求：**
```json
{
  "provider": "123",
  "account_id": "acc_123_1",
  "credential": "<jwt_or_cookie>",
  "entry": { "...PluginRemoteEntry..." },
  "force_refresh": false
}
```

**响应：**
```json
{
  "url": "https://cdn.123pan.cn/anime.mkv",
  "headers": {
    "User-Agent": "123Pan/2.0",
    "Referer": "https://www.123pan.com/"
  },
  "content_length": 1500000000,
  "expires_at_ms": 1765180000000,
  "is_hls": false,
  "updated_credential": null
}
```

> **提示**：当 `LocalStreamProxy` 拉流遇到上游 `403 / 410 / 412` 时，主程序会自动以 `force_refresh: true` 重新调用 `POST /provider/resolve` 获取最新直链与 Header，并自动保存插件返回的 `updated_credential`。
