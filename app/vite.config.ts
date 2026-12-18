import { configDefaults, defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";

// In development Tauri points the WebView at this port, so the port has to be fixed:
// letting Vite pick a free port itself means the window opens to a blank screen.
export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
    },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // Changes under src-tauri are cargo's business; having Vite watch them too only causes
    // pointless restarts
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    // GitDash runs in both WebView2 and WKWebView. Keep both engines in the compilation
    // contract so an optimization accepted by Chromium cannot silently become a macOS-only
    // syntax failure. Safari 14 is the WebKit floor for the configured macOS 11 bundle.
    target: ["chrome116", "safari14"],
    sourcemap: false,
  },
  test: {
    // Four workers instead of one per core, so a test run leaves the machine usable.
    maxWorkers: 4,
    // Cargo and the native app's Xcode build write under src-tauri/target, where the Swift
    // packages they check out carry test files of their own.
    exclude: [...configDefaults.exclude, "src-tauri/target/**"],
  },
});
