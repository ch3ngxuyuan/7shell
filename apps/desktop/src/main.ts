import { createPinia } from "pinia";
import { createApp } from "vue";

import App from "./App.vue";
// [custom] 当 URL 带有 ?detached= 参数时挂载系统级外部独立窗口外壳
import DetachedWindowApp from "./components/detached/DetachedWindowApp.vue";
import { i18n } from "./i18n";
import "./styles/globals.css";

const isDetachedWindow = new URLSearchParams(window.location.search).has("detached");
createApp(isDetachedWindow ? DetachedWindowApp : App)
  .use(createPinia())
  .use(i18n)
  .mount("#app");
