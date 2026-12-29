package dev.quantumlauncher.glfwfix;

import java.io.ByteArrayOutputStream;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.ProtectionDomain;
import java.util.Locale;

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
                return patchGlfwClass(classfileBuffer);
            }
        });
    }

    private static byte[] patchGlfwClass(byte[] classfile) {
        ByteBuffer buf = ByteBuffer.wrap(classfile);
        buf.position(8); // magic (4) + minor (2) + major (2)

        int cpCount = buf.getShort() & 0xFFFF;
        String[] utf8 = new String[cpCount];
        for (int i = 1; i < cpCount; i++) {
            int tag = buf.get() & 0xFF;
            switch (tag) {
                case 1: // CONSTANT_Utf8
                    int len = buf.getShort() & 0xFFFF;
                    byte[] bytes = new byte[len];
                    buf.get(bytes);
                    utf8[i] = new String(bytes, StandardCharsets.UTF_8);
                    break;
                case 3: case 4: case 9: case 10: case 11: case 12: case 17: case 18:
                    buf.position(buf.position() + 4);
                    break;
                case 5: case 6: // Long / Double take 2 CP slots
                    buf.position(buf.position() + 8);
                    i++;
                    break;
                case 7: case 8: case 16: case 19: case 20:
                    buf.position(buf.position() + 2);
                    break;
                case 15: // MethodHandle
                    buf.position(buf.position() + 3);
                    break;
                default:
                    return null;
            }
        }

        buf.position(buf.position() + 6); // access_flags + this_class + super_class
        int interfacesCount = buf.getShort() & 0xFFFF;
        buf.position(buf.position() + interfacesCount * 2);

        int fieldsCount = buf.getShort() & 0xFFFF;
        for (int i = 0; i < fieldsCount; i++) {
            buf.position(buf.position() + 6); // access_flags + name_index + descriptor_index
            skipAttributes(buf);
        }

        ByteArrayOutputStream out = new ByteArrayOutputStream(classfile.length);
        int lastCopied = 0;

        int methodsCount = buf.getShort() & 0xFFFF;
        for (int i = 0; i < methodsCount; i++) {
            buf.position(buf.position() + 2); // access_flags
            String name = utf8[buf.getShort() & 0xFFFF];
            String desc = utf8[buf.getShort() & 0xFFFF];
            boolean target = desc != null && desc.endsWith(")V")
                    && ("glfwSetWindowIcon".equals(name) || "nglfwSetWindowIcon".equals(name));

            int attrsCount = buf.getShort() & 0xFFFF;
            for (int j = 0; j < attrsCount; j++) {
                int attrStart = buf.position();
                int attrNameIdx = buf.getShort() & 0xFFFF;
                int attrLen = buf.getInt();
                int attrEnd = buf.position() + attrLen;

                if (target && "Code".equals(utf8[attrNameIdx])) {
                    out.write(classfile, lastCopied, attrStart - lastCopied);
                    buf.getShort(); // original max_stack
                    int maxLocals = buf.getShort() & 0xFFFF;

                    writeU2(out, attrNameIdx);
                    writeU4(out, 13);        // Code attr length: 2+2+4+1+2+2
                    writeU2(out, 0);         // max_stack
                    writeU2(out, maxLocals); // max_locals
                    writeU4(out, 1);         // code_length
                    out.write(0xB1);         // RETURN
                    writeU2(out, 0);         // exception_table_length
                    writeU2(out, 0);         // attributes_count (drop LineNumberTable/etc.)

                    lastCopied = attrEnd;
                }
                buf.position(attrEnd);
            }
        }

        if (lastCopied == 0) {
            return null;
        }
        out.write(classfile, lastCopied, classfile.length - lastCopied);
        return out.toByteArray();
    }

    private static void skipAttributes(ByteBuffer buf) {
        int count = buf.getShort() & 0xFFFF;
        for (int i = 0; i < count; i++) {
            buf.position(buf.position() + 2);
            int len = buf.getInt();
            buf.position(buf.position() + len);
        }
    }

    private static void writeU2(ByteArrayOutputStream out, int v) {
        out.write((v >>> 8) & 0xFF);
        out.write(v & 0xFF);
    }

    private static void writeU4(ByteArrayOutputStream out, int v) {
        out.write((v >>> 24) & 0xFF);
        out.write((v >>> 16) & 0xFF);
        out.write((v >>> 8) & 0xFF);
        out.write(v & 0xFF);
    }
}
