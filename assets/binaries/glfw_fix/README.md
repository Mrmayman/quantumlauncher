## `glfw_fix/glfw-icon-fix.jar`

- **Purpose:** Java agent that no-ops `GLFW.glfwSetWindowIcon` on macOS and Linux Wayland for Minecraft 1.13–1.20.1 with LWJGL 3.3+, preventing `GLFW error 65548: Cocoa: Regular windows do not have icons on macOS` or `GLFW error 65548: Wayland: The platform does not support setting the window icon`.

### Build steps

```sh
# on macOS
cp ~/Library/Application\ Support/QuantumLauncher/libraries/org/ow2/asm/asm/9.10.1/asm-9.10.1.jar .
# on Linux
cp ~/.local/share/QuantumLauncher/libraries/org/ow2/asm/asm/9.10.1/asm-9.10.1.jar .

rm -rf build && mkdir -p build
# preferably JDK 8
javac -source 8 -target 8 -cp asm-9.10.1.jar GlfwIconFixAgent.java -d build

(cd build && jar xf ../asm-9.10.1.jar)

cat > MANIFEST.MF <<'EOF'
Manifest-Version: 1.0
Premain-Class: GlfwIconFixAgent
EOF

jar cfm glfw-icon-fix.jar MANIFEST.MF -C build .
rm -rf build MANIFEST.MF asm-9.10.1.jar
```
