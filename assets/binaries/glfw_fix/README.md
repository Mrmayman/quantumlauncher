## `glfw_fix/glfw-icon-fix.jar`

- **Purpose:** Java agent that no-ops `GLFW.glfwSetWindowIcon` on macOS and Linux Wayland for Minecraft 1.13–1.20.1 with LWJGL 3.3+, preventing `GLFW error 65548: Cocoa: Regular windows do not have icons on macOS` or `GLFW error 65548: Wayland: The platform does not support setting the window icon`.

### Build steps

```sh
rm -rf build && mkdir -p build
javac -source 8 -target 8 GlfwIconFixAgent.java -d build

cat > MANIFEST.MF <<'EOF'
Manifest-Version: 1.0
Premain-Class: dev.quantumlauncher.glfwfix.GlfwIconFixAgent
EOF

jar cfm glfw-icon-fix.jar MANIFEST.MF -C build .
rm -rf build MANIFEST.MF
```
