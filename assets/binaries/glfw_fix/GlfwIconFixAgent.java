import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;
import java.util.Locale;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;

public final class GlfwIconFixAgent {
    public static void premain(String agentArgs, Instrumentation inst) {
        String os = System.getProperty("os.name", "").toLowerCase(Locale.ROOT);
        boolean isMac = os.contains("mac");
        boolean isWaylandLinux = os.contains("linux")
                && System.getenv("WAYLAND_DISPLAY") != null
                && !"x11".equalsIgnoreCase(System.getenv("GLFW_PLATFORM"));

        if (!isMac && !isWaylandLinux) {
            return;
        }

        inst.addTransformer(new ClassFileTransformer() {
            @Override
            public byte[] transform(
                    ClassLoader loader,
                    String className,
                    Class<?> classBeingRedefined,
                    ProtectionDomain protectionDomain,
                    byte[] classfileBuffer) {
                if (!"org/lwjgl/glfw/GLFW".equals(className)) {
                    return null;
                }

                ClassReader cr = new ClassReader(classfileBuffer);
                ClassWriter cw = new ClassWriter(cr, ClassWriter.COMPUTE_MAXS);
                ClassVisitor cv = new ClassVisitor(Opcodes.ASM9, cw) {
                    @Override
                    public MethodVisitor visitMethod(
                            int access,
                            String name,
                            String descriptor,
                            String signature,
                            String[] exceptions) {
                        MethodVisitor mv = super.visitMethod(access, name, descriptor, signature, exceptions);
                        if (mv != null
                                && descriptor.endsWith(")V")
                                && ("glfwSetWindowIcon".equals(name) || "nglfwSetWindowIcon".equals(name))) {
                            mv.visitCode();
                            mv.visitInsn(Opcodes.RETURN);
                            mv.visitMaxs(0, 0);
                            mv.visitEnd();
                            return null;
                        }
                        return mv;
                    }
                };
                cr.accept(cv, 0);
                return cw.toByteArray();
            }
        });
    }
}
