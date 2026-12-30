// Only this fixed source is launched. The Java compiler sees in-memory texts
// without a classpath or annotation processing. Stop at parse(), before any
// symbol resolution, class loading, generation or user code execution.
import com.sun.source.util.JavacTask;
import java.io.*;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.*;
import javax.tools.*;

public final class Inspector {
    static final JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
    static final List<String> options = List.of(
        "-proc:none", "-implicit:none", "-Xlint:none",
        "-classpath", "no-project-classes", "-sourcepath", "no-project-sources"
    );

    static String quote(String text) {
        StringBuilder value = new StringBuilder("\"");
        for (int i = 0; i < text.length() && i < 300; ++i) {
            char c = text.charAt(i);
            if (c == '\\' || c == '"') value.append('\\').append(c);
            else if (c < ' ' || Character.isSurrogate(c)) value.append(' ');
            else value.append(c);
        }
        return value.append('"').toString();
    }

    static String parse(String text, boolean audit) throws IOException {
        var diagnostics = new DiagnosticCollector<JavaFileObject>();
        var source = new SimpleJavaFileObject(URI.create("string:///Unit.java"), JavaFileObject.Kind.SOURCE) {
            @Override public CharSequence getCharContent(boolean ignore) { return text; }
        };
        try (var manager = compiler.getStandardFileManager(diagnostics, Locale.ROOT, StandardCharsets.UTF_8)) {
            var flags = new ArrayList<>(options);
            if (audit) flags.add("-Xmaxerrs");
            if (audit) flags.add("1");
            var task = (JavacTask) compiler.getTask(null, manager, diagnostics, flags, null, List.of(source));
            for (var ignored : task.parse()) { /* only materialize syntax trees */ }
            for (var error : diagnostics.getDiagnostics()) {
                if (error.getKind() != Diagnostic.Kind.ERROR) continue;
                String code = error.getCode().replaceAll("[^a-zA-Z0-9_]", "_");
                return "{\"line\":" + (error.getLineNumber() > 0 ? error.getLineNumber() : "null")
                    + ",\"column\":" + (error.getColumnNumber() > 0 ? error.getColumnNumber() : "null")
                    + ",\"code\":" + quote(code)
                    + ",\"message\":" + quote(error.getMessage(Locale.ROOT)) + "}";
            }
        }
        return null;
    }

    public static void main(String[] args) throws Exception {
        try (var input = new DataInputStream(new BufferedInputStream(new FileInputStream("sources.bin")))) {
            String version = new String(input.readNBytes(64), StandardCharsets.US_ASCII);
            boolean audit = input.readBoolean();
            int count = input.readInt();
            if (count <= 0 || count > 384) throw new IOException("Unexpected file count");
            boolean control = parse("class Good { int n = 1; }", audit) == null
                && parse("class Bad { int n = 1 }", audit) != null;
            var records = new StringJoiner(",");
            int failed = 0;
            for (int i = 0; i < count; i++) {
                int id = input.readInt();
                int length = input.readInt();
                if (id < 0 || length < 0 || length > 8 * 1024 * 1024) throw new IOException("Invalid source");
                byte[] bytes = input.readNBytes(length);
                if (bytes.length != length) throw new EOFException();
                String hash = HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes));
                String error = parse(new String(bytes, StandardCharsets.UTF_8), audit);
                if (error != null) ++failed;
                records.add("{\"id\":" + id + ",\"sha256\":" + quote(hash) + ",\"ok\":" + (error == null)
                    + ",\"error\":" + error + "}");
            }
            if (input.read() != -1) throw new IOException("Unexpected bytes");
            System.out.println("{\"version\":" + quote(version) + ",\"audit\":" + audit
                + ",\"control\":" + control + ",\"files\":[" + records + "]}");
            if (failed > 0) System.exit(1);
        }
    }
}
