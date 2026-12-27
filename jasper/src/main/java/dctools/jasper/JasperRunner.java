package dctools.jasper;

import java.awt.Font;
import java.awt.GraphicsEnvironment;
import java.awt.image.BufferedImage;
import java.io.BufferedReader;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import javax.imageio.ImageIO;

import net.sf.jasperreports.engine.JasperCompileManager;
import net.sf.jasperreports.engine.JasperFillManager;
import net.sf.jasperreports.engine.JasperPrint;
import net.sf.jasperreports.engine.JasperReport;
import net.sf.jasperreports.engine.data.JRMapCollectionDataSource;
import net.sf.jasperreports.engine.export.JRPdfExporter;
import net.sf.jasperreports.engine.util.JRLoader;
import net.sf.jasperreports.export.SimpleExporterInput;
import net.sf.jasperreports.export.SimpleOutputStreamExporterOutput;
import net.sf.jasperreports.export.SimplePdfExporterConfiguration;

/**
 * Мост DCTools → JasperReports.
 *
 * Запуск:
 *   java -jar dctools-jasper.jar --template label-30x20.jrxml
 *        --output этикетки.pdf --data rows.tsv [--show-code true]
 *
 * rows.tsv — UTF-8 TSV без заголовка, по одной этикетке в строке:
 *   heading, price, production_date, expiry, batch, code, datamatrix_png_path
 *
 * DataMatrix передаётся в шаблон параметром datamatrix (java.lang.Object),
 * поэтому отчёт заполняется по одному разу на этикетку, а полученные
 * JasperPrint склеиваются в один PDF.
 */
public final class JasperRunner {
    private JasperRunner() {}

    public static void main(String[] args) {
        // В shaded-jar commons-logging иначе падает при инициализации
        // JRBaseFiller; логирование мосту не нужно.
        System.setProperty("org.apache.commons.logging.Log", "org.apache.commons.logging.impl.NoOpLog");
        System.setProperty("java.awt.headless", "true");
        try {
            run(args);
        } catch (Exception error) {
            System.err.println("Ошибка JasperReports: " + error.getMessage());
            error.printStackTrace(System.err);
            System.exit(2);
        }
    }

    private static void run(String[] args) throws Exception {
        String template = option(args, "--template", null);
        String output = option(args, "--output", null);
        String data = option(args, "--data", null);
        String cacheDir = option(args, "--cache-dir", null);
        if ("--version".equals(firstArg(args))) {
            System.out.println("dctools-jasper 1.0.0");
            return;
        }
        if (template == null || output == null || data == null) {
            throw new IllegalArgumentException(
                "использование: --template <jrxml> --output <pdf> --data <tsv> [--show-code true|false]"
            );
        }
        boolean showCode = !"false".equalsIgnoreCase(option(args, "--show-code", "true"));

        registerBundledFonts();

        JasperReport report = loadOrCompile(Path.of(template), cacheDir);
        List<Map<String, Object>> rows = readRows(Path.of(data));
        if (rows.isEmpty()) {
            throw new IllegalArgumentException("в файле данных нет ни одной этикетки");
        }

        List<JasperPrint> prints = new ArrayList<>(rows.size());
        for (int index = 0; index < rows.size(); index++) {
            Map<String, Object> row = rows.get(index);
            String datamatrix = asString(row.remove("datamatrix"));
            Map<String, Object> params = new HashMap<>();
            params.put("show_code", Boolean.valueOf(showCode));
            if (datamatrix != null && !datamatrix.isEmpty()) {
                BufferedImage image = ImageIO.read(Path.of(datamatrix).toFile());
                if (image == null) {
                    throw new IllegalArgumentException(
                        "этикетка №" + (index + 1) + ": не удалось прочитать DataMatrix PNG: " + datamatrix
                    );
                }
                params.put("datamatrix", image);
            }
            JRMapCollectionDataSource source = new JRMapCollectionDataSource(List.of(row));
            JasperPrint print = JasperFillManager.fillReport(report, params, source);
            prints.add(print);
        }

        Path outPath = Path.of(output).toAbsolutePath();
        if (outPath.getParent() != null) {
            Files.createDirectories(outPath.getParent());
        }
        JRPdfExporter exporter = new JRPdfExporter();
        exporter.setExporterInput(SimpleExporterInput.getInstance(prints));
        exporter.setExporterOutput(new SimpleOutputStreamExporterOutput(outPath.toFile()));
        SimplePdfExporterConfiguration configuration = new SimplePdfExporterConfiguration();
        exporter.setConfiguration(configuration);
        exporter.exportReport();

        int pages = prints.stream().mapToInt(print -> print.getPages().size()).sum();
        System.out.println("pages=" + pages);
    }

    /**
     * Компилирует .jrxml в кэш .jasper (по имени, размеру и времени изменения)
     * и переиспользует его между запусками — компиляция ECJ заметно дольше
     * самого заполнения отчёта.
     */
    private static JasperReport loadOrCompile(Path template, String cacheDirArg) throws Exception {
        Path templateAbs = template.toAbsolutePath();
        Path cacheDir = cacheDirArg == null || cacheDirArg.isBlank()
            ? Path.of(System.getProperty("java.io.tmpdir"), "dctools-jasper-cache")
            : Path.of(cacheDirArg);
        Files.createDirectories(cacheDir);
        long modified = Files.getLastModifiedTime(templateAbs).toMillis();
        long size = Files.size(templateAbs);
        String stem = templateAbs.getFileName().toString().replaceAll("[^A-Za-z0-9._-]", "_");
        Path cache = cacheDir.resolve(stem + "-" + modified + "-" + size + ".jasper");
        if (!Files.isRegularFile(cache)) {
            Path temp = cacheDir.resolve(stem + "-" + ProcessHandle.current().pid() + ".tmp");
            JasperCompileManager.compileReportToFile(templateAbs.toString(), temp.toString());
            try {
                Files.move(temp, cache, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
            } catch (Exception error) {
                Files.move(temp, cache, StandardCopyOption.REPLACE_EXISTING);
            }
        }
        Object loaded = JRLoader.loadObject(cache.toFile());
        if (loaded instanceof JasperReport report) {
            return report;
        }
        throw new IllegalStateException("кэш JasperReports повреждён: " + cache);
    }

    private static List<Map<String, Object>> readRows(Path path) throws Exception {
        List<Map<String, Object>> rows = new ArrayList<>();
        try (BufferedReader reader = Files.newBufferedReader(path, StandardCharsets.UTF_8)) {
            String line;
            while ((line = reader.readLine()) != null) {
                if (line.isEmpty()) {
                    continue;
                }
                String[] parts = line.split("\t", -1);
                Map<String, Object> row = new LinkedHashMap<>();
                row.put("heading", value(parts, 0));
                row.put("price", value(parts, 1));
                row.put("production_date", value(parts, 2));
                row.put("expiry", value(parts, 3));
                row.put("batch", value(parts, 4));
                row.put("code", value(parts, 5));
                row.put("datamatrix", value(parts, 6));
                rows.add(row);
            }
        }
        return rows;
    }

    private static String value(String[] parts, int index) {
        if (index >= parts.length) {
            return null;
        }
        String text = parts[index];
        return text.isEmpty() ? null : text;
    }

    private static String asString(Object value) {
        return value == null ? null : value.toString();
    }

    private static String firstArg(String[] args) {
        return args.length == 0 ? null : args[0];
    }

    private static String option(String[] args, String name, String defaultValue) {
        for (int i = 0; i < args.length; i++) {
            if (name.equals(args[i]) && i + 1 < args.length) {
                return args[i + 1];
            }
        }
        return defaultValue;
    }

    private static void registerBundledFonts() {
        GraphicsEnvironment env = GraphicsEnvironment.getLocalGraphicsEnvironment();
        for (String resource : new String[]{
            "/fonts/JetBrainsMono-Regular.ttf",
            "/fonts/JetBrainsMono-Bold.ttf"
        }) {
            try (InputStream stream = JasperRunner.class.getResourceAsStream(resource)) {
                if (stream != null) {
                    env.registerFont(Font.createFont(Font.TRUETYPE_FONT, stream));
                }
            } catch (Exception error) {
                System.err.println("Не удалось зарегистрировать шрифт " + resource + ": " + error);
            }
        }
    }
}
