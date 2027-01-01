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

import javax.xml.parsers.DocumentBuilderFactory;
import javax.xml.transform.OutputKeys;
import javax.xml.transform.Transformer;
import javax.xml.transform.TransformerFactory;
import javax.xml.transform.dom.DOMSource;
import javax.xml.transform.stream.StreamResult;
import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.Node;
import org.w3c.dom.NodeList;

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

        Path templatePath = Path.of(template);
        Path cache = cacheDirectory(cacheDir);
        List<Map<String, Object>> rows = readRows(Path.of(data));
        if (rows.isEmpty()) {
            throw new IllegalArgumentException("в файле данных нет ни одной этикетки");
        }

        Map<String, JasperReport> reports = new HashMap<>();
        List<JasperPrint> prints = new ArrayList<>(rows.size());
        for (int index = 0; index < rows.size(); index++) {
            Map<String, Object> row = rows.get(index);
            Layout layout = Layout.of(row, showCode);
            JasperReport report = reports.get(layout.key());
            if (report == null) {
                report = loadAdaptiveReport(templatePath, cache, layout);
                reports.put(layout.key(), report);
            }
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
    private static Path cacheDirectory(String cacheDirArg) throws Exception {
        Path cacheDir = cacheDirArg == null || cacheDirArg.isBlank()
            ? Path.of(System.getProperty("java.io.tmpdir"), "dctools-jasper-cache")
            : Path.of(cacheDirArg);
        Files.createDirectories(cacheDir);
        return cacheDir;
    }

    /** Набор непустых полей одной этикетки: от него зависит вертикальная раскладка. */
    private static final class Layout {
        final boolean heading;
        final boolean price;
        final boolean productionDate;
        final boolean expiry;
        final boolean batch;
        final boolean code;

        private Layout(Map<String, Object> row, boolean showCode) {
            heading = hasValue(row.get("heading"));
            price = hasValue(row.get("price"));
            productionDate = hasValue(row.get("production_date"));
            expiry = hasValue(row.get("expiry"));
            batch = hasValue(row.get("batch"));
            code = showCode && hasValue(row.get("code"));
        }

        static Layout of(Map<String, Object> row, boolean showCode) {
            return new Layout(row, showCode);
        }

        String key() {
            return (heading ? "h" : "") + (price ? "p" : "")
                + (productionDate ? "d" : "") + (expiry ? "e" : "")
                + (batch ? "b" : "") + (code ? "c" : "");
        }
    }

    private static boolean hasValue(Object value) {
        return value != null && !value.toString().trim().isEmpty();
    }

    /**
     * Готовит адаптивную версию шаблона под конкретный набор полей:
     * DataMatrix и видимые подписи собираются в единый блок, который
     * центрируется по вертикали с безопасными отступами от краёв этикетки.
     * При нехватке места уменьшается DataMatrix, а не отступы.
     */
    private static JasperReport loadAdaptiveReport(Path template, Path cache, Layout layout)
        throws Exception {
        Path templateAbs = template.toAbsolutePath();
        long modified = Files.getLastModifiedTime(templateAbs).toMillis();
        long size = Files.size(templateAbs);
        String stem = templateAbs.getFileName().toString().replaceAll("[^A-Za-z0-9._-]", "_");
        String layoutKey = layout.key().isEmpty() ? "empty" : layout.key();
        Path adapted = cache.resolve(stem + "-" + modified + "-" + size + "-auto-" + layoutKey + ".jrxml");
        if (!Files.isRegularFile(adapted)) {
            writeAdaptiveTemplate(templateAbs, adapted, layout);
        }
        return loadOrCompile(adapted, cache.toString());
    }

    private static void writeAdaptiveTemplate(Path template, Path target, Layout layout)
        throws Exception {
        DocumentBuilderFactory factory = DocumentBuilderFactory.newInstance();
        factory.setNamespaceAware(true);
        Document doc = factory.newDocumentBuilder().parse(template.toFile());
        Element root = doc.getDocumentElement();
        int pageW = attrInt(root, "pageWidth");
        int pageH = attrInt(root, "pageHeight");
        if (pageW <= 0 || pageH <= 0) {
            throw new IllegalStateException("в шаблоне не заданы pageWidth/pageHeight: " + template);
        }

        Element image = firstByTag(doc, "image");
        Element imageEl = image == null ? null : firstChild(image, "reportElement");
        if (imageEl == null) {
            throw new IllegalStateException("в шаблоне нет DataMatrix-изображения: " + template);
        }
        int imageX = attrInt(imageEl, "x");
        int imageY = attrInt(imageEl, "y");
        int imageW = attrInt(imageEl, "width");
        int imageH = attrInt(imageEl, "height");
        if (imageW <= 0 || imageH <= 0) {
            throw new IllegalStateException("у изображения DataMatrix нулевой размер: " + template);
        }

        List<TextFieldInfo> fields = new ArrayList<>();
        NodeList nodes = doc.getElementsByTagNameNS("*", "textField");
        for (int i = 0; i < nodes.getLength(); i++) {
            Element field = (Element) nodes.item(i);
            Element element = firstChild(field, "reportElement");
            if (element == null) {
                continue;
            }
            String name = fieldName(field);
            if (name == null) {
                // Пользовательское поле без printWhenExpression оставляем как есть,
                // но учитываем его высоту, чтобы не наехать на него блоком.
                fields.add(new TextFieldInfo(null, element, attrInt(element, "height"), true));
            } else {
                fields.add(new TextFieldInfo(name, element, attrInt(element, "height"), isVisible(name, layout)));
            }
        }

        int minSide = Math.min(pageW, pageH);
        int safe = Math.max(2, (int) Math.ceil(minSide * 0.03));
        int gap = 0;
        int textHeight = 0;
        for (TextFieldInfo field : fields) {
            if (field.visible) {
                textHeight += Math.max(1, field.height);
            }
        }
        if (textHeight > 0) {
            gap = Math.max(2, (int) Math.round(minSide * 0.02));
        }

        int available = pageH - 2 * safe;
        int maxImage = available - textHeight - gap;
        if (maxImage < 1) {
            // Экстремально плотная этикетка: оставляем хотя бы минимальный код
            // и уменьшаем поля до одного пикселя, чтобы не уйти в минус.
            safe = 1;
            gap = Math.min(gap, 1);
            available = pageH - 2;
            maxImage = Math.max(1, available - textHeight - gap);
        }
        int dmHeight = Math.min(imageH, Math.max(1, maxImage));
        double scale = dmHeight / (double) imageH;
        int dmWidth = Math.max(1, (int) Math.round(imageW * scale));
        if (dmWidth > pageW - 2 * safe) {
            dmWidth = Math.max(1, pageW - 2 * safe);
            dmHeight = Math.max(1, (int) Math.round(imageH * (dmWidth / (double) imageW)));
        }
        int contentHeight = dmHeight + gap + textHeight;
        int top = Math.max(safe, (pageH - contentHeight) / 2);

        imageEl.setAttribute("x", Integer.toString((pageW - dmWidth) / 2));
        imageEl.setAttribute("y", Integer.toString(top));
        imageEl.setAttribute("width", Integer.toString(dmWidth));
        imageEl.setAttribute("height", Integer.toString(dmHeight));

        int cursor = top + dmHeight + gap;
        for (TextFieldInfo field : fields) {
            if (!field.visible) {
                continue;
            }
            field.element.setAttribute("y", Integer.toString(cursor));
            cursor += Math.max(1, field.height);
        }

        Transformer transformer = TransformerFactory.newInstance().newTransformer();
        transformer.setOutputProperty(OutputKeys.ENCODING, "UTF-8");
        transformer.setOutputProperty(OutputKeys.OMIT_XML_DECLARATION, "no");
        Path parent = target.toAbsolutePath().getParent();
        if (parent != null) {
            Files.createDirectories(parent);
        }
        Path temp = target.resolveSibling(target.getFileName().toString() + "." + ProcessHandle.current().pid() + ".tmp");
        try (java.io.OutputStream out = Files.newOutputStream(temp)) {
            transformer.transform(new DOMSource(doc), new StreamResult(out));
        }
        try {
            Files.move(temp, target, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
        } catch (Exception error) {
            Files.move(temp, target, StandardCopyOption.REPLACE_EXISTING);
        }
    }

    private static final class TextFieldInfo {
        final String name;
        final Element element;
        final int height;
        final boolean visible;

        TextFieldInfo(String name, Element element, int height, boolean visible) {
            this.name = name;
            this.element = element;
            this.height = Math.max(1, height);
            this.visible = visible;
        }
    }

    private static boolean isVisible(String name, Layout layout) {
        return switch (name) {
            case "heading" -> layout.heading;
            case "price" -> layout.price;
            case "production_date" -> layout.productionDate;
            case "expiry" -> layout.expiry;
            case "batch" -> layout.batch;
            case "code" -> layout.code;
            default -> true;
        };
    }

    private static String fieldName(Element textField) {
        Element reportElement = firstChild(textField, "reportElement");
        Element when = reportElement == null ? null : firstChild(reportElement, "printWhenExpression");
        if (when == null) {
            return null;
        }
        String expression = when.getTextContent();
        for (String name : new String[]{"heading", "price", "production_date", "expiry", "batch", "code"}) {
            if (expression.contains("$F{" + name + "}")) {
                return name;
            }
        }
        return null;
    }

    private static Element firstByTag(Document doc, String localName) {
        NodeList nodes = doc.getElementsByTagNameNS("*", localName);
        return nodes.getLength() == 0 ? null : (Element) nodes.item(0);
    }

    private static Element firstChild(Element parent, String localName) {
        for (Node node = parent.getFirstChild(); node != null; node = node.getNextSibling()) {
            if (node instanceof Element element && localName.equals(element.getLocalName())) {
                return element;
            }
        }
        return null;
    }

    private static int attrInt(Element element, String name) {
        String value = element.getAttribute(name);
        if (value == null || value.isBlank()) {
            return 0;
        }
        return (int) Math.round(Double.parseDouble(value));
    }

    private static JasperReport loadOrCompile(Path template, String cacheDirArg) throws Exception {
        Path templateAbs = template.toAbsolutePath();
        Path cacheDir = cacheDirectory(cacheDirArg);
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
