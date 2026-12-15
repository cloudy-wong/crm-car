// CRM-Car 同源运行期配置（通过同源外部脚本加载，满足 CSP script-src 'self'）。
// 由 scripts/proxy/install-web.sh 注入到已部署的 web/dist/index.html；不改 web/ 源码。
// 浏览器请求 /api/* 由反向代理剥离 /api 前缀后转发到 127.0.0.1:8787。
window.__CRM_API_BASE__ = "/api";
