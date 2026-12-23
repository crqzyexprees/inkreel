// Test only: a Java agent that makes Jsoup report every CSS selector an extension asks for
// (one call added at the start of QueryParser.parse(String)), so pages can be made to fit.
import java.lang.instrument.*; import org.objectweb.asm.*;
public class Agent {
  public static void premain(String a, Instrumentation inst) {
    inst.addTransformer(new ClassFileTransformer() { public byte[] transform(ClassLoader l, String name, Class<?> c, java.security.ProtectionDomain d, byte[] b) {
      if (!"org/jsoup/select/QueryParser".equals(name)) return null;
      ClassReader r = new ClassReader(b); ClassWriter w = new ClassWriter(r, 0);
      r.accept(new ClassVisitor(Opcodes.ASM9, w) { public MethodVisitor visitMethod(int acc, String n, String desc, String sig, String[] ex) { MethodVisitor mv = super.visitMethod(acc, n, desc, sig, ex);
        if (!n.equals("parse") || !desc.equals("(Ljava/lang/String;)Lorg/jsoup/select/Evaluator;")) return mv;
        return new MethodVisitor(Opcodes.ASM9, mv) { public void visitCode() { super.visitCode(); visitVarInsn(Opcodes.ALOAD, 0); visitMethodInsn(Opcodes.INVOKESTATIC, "Fit", "rec", "(Ljava/lang/String;)V", false); } }; } }, 0);
      return w.toByteArray(); } });
  }
}
