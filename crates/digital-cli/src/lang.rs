//! CLI localization (`--lang` / `DIGITAL_LANG`).
//!
//! English is the default and matches the original `lang_en.xml` strings
//! byte for byte. Chinese strings come from `lang_zh.xml`; German, Spanish,
//! French, Italian and Portuguese come from the corresponding `lang_*.xml`
//! bundles. Keys missing in a bundle fall back to English, matching the
//! original loader.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Zh,
    De,
    Es,
    Fr,
    It,
    Pt,
}

impl Lang {
    /// Parses a language code (`en`, `zh`, `de`, `es`, `fr`, `it`, `pt`,
    /// `zh-CN`, `pt_BR`, ...).
    pub fn from_code(code: &str) -> Option<Lang> {
        let lower = code.trim().to_ascii_lowercase();
        let primary = lower.split(['-', '_']).next().unwrap_or("");
        match primary {
            "en" => Some(Lang::En),
            "zh" => Some(Lang::Zh),
            "de" => Some(Lang::De),
            "es" => Some(Lang::Es),
            "fr" => Some(Lang::Fr),
            "it" => Some(Lang::It),
            "pt" => Some(Lang::Pt),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Zh => "zh",
            Lang::De => "de",
            Lang::Es => "es",
            Lang::Fr => "fr",
            Lang::It => "it",
            Lang::Pt => "pt",
        }
    }

    /// Returns the localized string for `key` (English fallback).
    pub fn get(self, key: &str) -> &'static str {
        for (k, values) in STRINGS {
            if *k == key {
                let value = values[self as usize];
                return if value.is_empty() { values[0] } else { value };
            }
        }
        ""
    }

    /// Replaces `{0}`, `{1}`, ... placeholders in the localized string.
    pub fn format(self, key: &str, args: &[&str]) -> String {
        let mut s = self.get(key).to_string();
        for (i, arg) in args.iter().enumerate() {
            s = s.replace(&format!("{{{i}}}"), arg);
        }
        s
    }
}

const STRINGS: &[(&str, [&str; 7])] = &[
    (
        "cli_nonOptionalArgumentMissing_N",
        [
            "The non-optional argument {0} is missing.",
            "缺少非可选参数 {0}",
            "Es fehlt das nicht optionale Argument {0}.",
            "El argumento no-opcional {0} no se encuentra.",
            "L'argument non optionnel {0} est manquant.",
            "L'argomento obbligatorio {0} è mancante.",
            "Falta o argumento não opcional {0}",
        ],
    ),
    (
        "cli_notABool_N",
        [
            "The value {0} is not a boolean.",
            "{0} 不是布尔类型",
            "Der Wert {0} ist kein bool.",
            "El valor {0} no es booleano.",
            "La valeur {0} n'est pas un booléen.",
            "Il valore {0} non è un booleano.",
            "O valor {0} não é lógico.",
        ],
    ),
    (
        "cli_notANumber_N",
        [
            "The value {0} is not a number.",
            "{0} 不是数字",
            "Der Wert {0} ist keine Zahl.",
            "El valor {0} no es un número.",
            "La valeur {0} n'est pas un nombre.",
            "Il valore {0} non è un numero.",
            "O valor {0} não é número.",
        ],
    ),
    (
        "cli_noArgument_N_available",
        [
            "The argument {0} is not defined.",
            "参数 {0} 未定义",
            "Das Argument {0} ist nicht definiert.",
            "El argumento {0} no está definido.",
            "L'argument {0} n'est pas défini.",
            "L'argomento {0} non è definito.",
            "Indefinido o argumento {0}.-",
        ],
    ),
    (
        "cli_notEnoughArgumentsGiven",
        [
            "There are not enough arguments.",
            "缺少参数",
            "Es sind nicht genug Argumente vorhanden.",
            "No hay suficientes argumentos.",
            "Il n'y a pas assez d'arguments.",
            "Non ci sono abbastanza argomenti.",
            "Não há argumentos suficientes.",
        ],
    ),
    (
        "cli_toMuchArguments",
        [
            "There are too many arguments.",
            "太多参数",
            "Es gibt zu viele Argumente.",
            "Hay demasiados argumentos.",
            "Il y a trop d'arguments.",
            "Ci sono troppi argomenti.",
            "Há argumentos demais.",
        ],
    ),
    (
        "cli_invalidType_N",
        [
            "Invalid type.",
            "无效类型",
            "Ungültiger Typ.",
            "Tipo no válido.",
            "Type invalide.",
            "Tipo invalido.",
            "Tipo inválido.",
        ],
    ),
    (
        "cli_command_N_hasNoSubCommand_N",
        [
            "The command {0} has no sub-command {1}.",
            "{0} 没有子命令 {1}",
            "Der Befehl {0} hat keinen Subbefehl {1}.",
            "El comando {0} no tiene subcomando {1}.",
            "La commande {0} n'a pas de sous-commande {1}.",
            "Il comando {0} non ha nessun sottocomando {1}.",
            "O comando {0} não tem subcomando {1}.",
        ],
    ),
    (
        "cli_options",
        [
            "Options:",
            "选项",
            "Optionen:",
            "Opciones:",
            "Options:",
            "Opzioni:",
            "Opções:",
        ],
    ),
    (
        "cli_help_test",
        [
            "The first file name specifies the circuit to be tested.\\n        If a second file name is specified, the test cases are executed from this file.\\n        If no second file name is specified, the tests are executed from the first file.\\n    ",
            "第一个文件名指定将要被测的电路。如果指定第二个文件名，则执行该文件中的测试用例。",
            "Der erste Dateiname gibt die zu testende Schaltung an.\n        Wenn ein zweiter Dateiname angegeben wird, werden die Testfälle aus dieser Datei ausgeführt.\n        Wird kein zweiter Dateiname angegeben, werden die Tests aus der ersten Datei ausgeführt.",
            "El primer nombre de archivo específica el circuito que se va a probar.\n        Si se especifica un segundo nombre de archivo, los casos de prueba se ejecutan para este archivo.\n        Si no se especifica el segundo nombre de archivo, los casos de prueba se ejecutan para el primer archivo.",
            "Le premier nom de fichier spécifie le nom du circuit à tester.\n        Si un second nom de fichier est spécifié, les tests sont exécutés à partir de ce fichier.\n        Sinon, les tests sont exécutés à partir du premier fichier.",
            "Il primo nome di file specifica il circuito da testare.\n        Se un secondo nome di file è specificato, i test case sono eseguiti da questo file.\n        Se nessun secondo nome è specificato, i test case sono eseguiti dal primo file.",
            "O primeiro nome de arquivo especificará o circuito a ser testado.\n        Se um segundo nome de arquivo for especificado, os casos de testes serão executados a partir desse arquivo.\n        Se não houver um segundo nome de arquivo especificado, os testes serão executados a partir do primeiro arquivo.",
        ],
    ),
    (
        "cli_help_test_circ",
        [
            "Name of the file to be tested.",
            "待测文件的文件名",
            "Name der zu testenden Datei.",
            "Nombre del archivo que se va a probar.",
            "Nom du fichier à être testé.",
            "Nome del file da testare.",
            "Nome do arquivo a ser testado.",
        ],
    ),
    (
        "cli_help_test_tests",
        [
            "Name of a file with test cases.",
            "测试用例文件的文件名",
            "Name einer Datei mit Testfällen.",
            "Nombre del archivo con casos de prueba.",
            "Nom du fichier avec les tests.",
            "Nome di un file con i test case.",
            "Nome do arquivo com os casos para testes.",
        ],
    ),
    (
        "cli_help_test_allowMissingInputs",
        [
            "Allows the lack of inputs in the circuit which are\\n        defined in the test case. This can be useful if there are several possible solutions which may\\n        depend on different inputs.\\n    ",
            "允许电路中缺少测试用例中定义的输入。 如果有几种可能的解决方案可能取决于不同的输入，这将很有用。",
            "Erlaubt das Fehlen von Eingängen in der Schaltung die im\n        Testfall definiert sind. Dies kann sinnvoll sein, wenn es mehrere mögliche Lösungen gibt, die von\n        verschiedenen Eingängen abhängig sein können.",
            "Permite que no haya entradas en el circuito que están definidas en\n        el caso de prueba.\n        Esto puede ser útil si hay varias posibles soluciones que dependen de diferentes entradas.",
            "Permet l'omission d'entrées dans le circuit qui sont définies dans\n        le test.\n        Cela peut être utile s'il y a plusieurs solutions qui peuvent dépendre d'entrées différentes.",
            "Consente la mancanza di ingressi nel circuito definiti nel test case. Questo può essere utile quando ci\n        sono più possibili soluzioni che possono dipendere da ingressi differenti.",
            "Permite-se que entradas faltantes no circuito sejam definidas no\n        caso de teste. Isso poderá ser útil se houver\n        várias soluções que possam depender de diferentes entradas.",
        ],
    ),
    (
        "cli_help_test_verbose",
        [
            "If set, the value table is output in case of an error.",
            "如果设置，当发生错误时，输出相关值的表格。",
            "Wenn gesetzt, wird im Fehlerfall die Wertetabelle ausgegeben.",
            "Si se activa, en caso de error se muestra el valor de la tabla.",
            "Si activé, la table des valeurs est émise en cas d'erreur.",
            "Se impostato, la tabella dei valori viene visualizzata nel caso di un errore.",
            "Se definido, a tabela de valores será exibida em caso de erro.",
        ],
    ),
    (
        "cli_thereAreTestFailures",
        [
            "Tests have failed.",
            "测试失败",
            "Es sind Tests fehlgeschlagen.",
            "Las pruebas han fallado.",
            "Les tests ont échoué.",
            "I test hanno fallito.",
            "Testes falharam.",
        ],
    ),
    (
        "cli_errorExecutingTests",
        [
            "An error has occurred during the execution of the tests.",
            "执行测试时发生错误",
            "Es ist ein Fehler bei der Ausführung der Tests aufgetreten.",
            "Hubo un eerror durante la ejecución de las pruebas.",
            "Une erreur s'est produite lors de l'exécution des tests.",
            "Un errore si è verificato durante l'esecuzione dei test.",
            "Um erro ocorreu durante a execução dos testes.",
        ],
    ),
    (
        "cli_help_svg",
        [
            "Can be used to create an SVG file from a circuit.",
            "根据电路创建 SVG 文件",
            "Kann verwendet werden, um aus einer Schaltung\n        eine SVG-Datei zu erzeugen.",
            "Puede usarse para crear un archivo SVG a partir de un circuito.",
            "Peut être utilisé pour créer un fichier SVG à partir d'un circuit.",
            "Può essere utilizzato per creare un file SVG da un circuito.",
            "Poderá ser usado para criar um arquivo SVG a partir de um circuito.",
        ],
    ),
    (
        "cli_help_svg_dig",
        [
            "The file name of the circuit.",
            "电路文件名",
            "Der Dateiname der Schaltung.",
            "Nombre del archivo del circuito.",
            "Le nom de fichier du circuit.",
            "Il nome del file che rappresenta il circuito.",
            "O nome do arquivo do circuito.",
        ],
    ),
    (
        "cli_help_svg_svg",
        [
            "The name of the SVG file to be written.",
            "SVG 文件名",
            "Der Name der zu schreibenden SVG-Datei.",
            "Nombre del archivo SVG que se va a escribir.",
            "Le nom du fichier SVG à créer.",
            "Il nome del file SVG che verrà scritto.",
            "O nome do arquivo SVG a ser gravado.",
        ],
    ),
    (
        "cli_help_svg_ieee",
        [
            "Use the IEEE symbols.",
            "使用 IEEE 符号",
            "Verwendung der IEEE Symbole.",
            "Uso de los símbolos IEEE.",
            "Utiliser les symboles IEEE.",
            "Usa i simboli IEEE.",
            "Usar símbolos IEEE.",
        ],
    ),
    (
        "cli_help_svg_LaTeX",
        [
            "Text is inserted in LaTeX notation. Inkscape is required for further processing.",
            "",
            "Der Text wird in LaTeX-Notation eingefügt. Für die Weiterverarbeitung ist Inkscape erforderlich.",
            "El texto se inserta en notación LaTeX. Se requiere Inkscape para su procesamiento posterior.",
            "Le texte est inséré en notation LaTeX. Inkscape est requis pour le traitement ultérieur.",
            "Il testo viene inserito in notazione LaTeX. Inkscape è necessario per l'ulteriore elaborazione.",
            "O texto é inserido em notação LaTeX. O Inkscape é necessário para processamento adicional.",
        ],
    ),
    (
        "cli_help_svg_pinsInMathMode",
        [
            "For pin labels, use math mode even if no indexes are contained.",
            "",
            "Für Pin-Beschriftungen den Mathematikmodus verwenden, auch wenn keine Indizes enthalten sind.",
            "Para las etiquetas de pines, use el modo matemático incluso si no contienen índices.",
            "Pour les étiquettes de broches, utiliser le mode mathématique même si aucun indice n'est contenu.",
            "Per le etichette dei pin, usare la modalità matematica anche se non contengono indici.",
            "Para rótulos de pinos, use o modo matemático mesmo que não contenham índices.",
        ],
    ),
    (
        "cli_help_svg_hideTest",
        [
            "The test cases are not exported.",
            "",
            "Die Testfälle werden nicht exportiert.",
            "Los casos de prueba no se exportan.",
            "Les cas de test ne sont pas exportés.",
            "I test case non vengono esportati.",
            "Os casos de teste não são exportados.",
        ],
    ),
    (
        "cli_help_svg_noShapeFilling",
        [
            "Polygons are not filled.",
            "",
            "Polygone werden nicht gefüllt.",
            "Los polígonos no se rellenan.",
            "Les polygones ne sont pas remplis.",
            "I poligoni non vengono riempiti.",
            "Os polígonos não são preenchidos.",
        ],
    ),
    (
        "cli_help_svg_smallIO",
        [
            "Inputs and outputs are represented as small circles.",
            "",
            "Ein- und Ausgänge werden als kleine Kreise dargestellt.",
            "Las entradas y salidas se representan como pequeños círculos.",
            "Les entrées et sorties sont représentées par de petits cercles.",
            "Ingressi e uscite sono rappresentati come piccoli cerchi.",
            "Entradas e saídas são representadas como pequenos círculos.",
        ],
    ),
    (
        "cli_help_svg_noPinMarker",
        [
            "The blue and red pin markers on the symbols are omitted.",
            "",
            "Die blauen und roten Pin-Markierungen an den Symbolen werden weggelassen.",
            "Se omiten los marcadores de pin azules y rojos en los símbolos.",
            "Les marqueurs de broche bleus et rouges sur les symboles sont omis.",
            "I marcatori dei pin blu e rossi sui simboli vengono omessi.",
            "Os marcadores de pino azuis e vermelhos nos símbolos são omitidos.",
        ],
    ),
    (
        "cli_help_svg_thinnerLines",
        [
            "If set, the lines are drawn slightly thinner.",
            "",
            "Wenn gesetzt, werden die Linien etwas dünner gezeichnet.",
            "Si se activa, las líneas se dibujan un poco más finas.",
            "Si activé, les lignes sont dessinées un peu plus fines.",
            "Se impostato, le linee vengono disegnate leggermente più sottili.",
            "Se definido, as linhas são desenhadas um pouco mais finas.",
        ],
    ),
    (
        "cli_help_svg_highContrast",
        [
            "The wires and the text of the pins are displayed in black.",
            "",
            "Die Drähte und der Text der Pins werden schwarz dargestellt.",
            "Los cables y el texto de los pines se muestran en negro.",
            "Les fils et le texte des broches sont affichés en noir.",
            "I fili e il testo dei pin vengono visualizzati in nero.",
            "Os fios e o texto dos pinos são exibidos em preto.",
        ],
    ),
    (
        "cli_help_svg_monochrome",
        [
            "Only gray colors are used.",
            "",
            "Es werden nur Graustufen verwendet.",
            "Solo se usan colores grises.",
            "Seules des couleurs grises sont utilisées.",
            "Vengono usati solo colori grigi.",
            "Apenas cores cinzentas são usadas.",
        ],
    ),
    (
        "cli_errorCreatingSVG",
        [
            "Error while creating the SVG file!",
            "创建 SVG 文件遇到错误！",
            "Fehler bei der Erzeugung der SVG Datei!",
            "Error al crear el archivo SVG.",
            "Erreur lors de la création du fichier SVG!",
            "Errore durante la creazione del file SVG!",
            "Erro na criação do arquivo SVG!",
        ],
    ),
    (
        "cli_help_stats",
        [
            "Creates a CSV file which contains the circuit statistics.\\n        All components used are listed in the CSV file.\\n    ",
            "创建包含电路统计信息的 CSV 文件。",
            "Erzeugt eine CSV Datei welche die Schaltungsstatistik enthält.\n        Aufgeführt sind alle verwendeten Komponenten.",
            "Crea un archivo CSV que contiene las estadísticas del circuito.\n        Todos los componentes se listan en un archivo CSV.",
            "Créer un fichier CSV qui contient les statistiques du circuit.\n        Tous les composants sont listées dans le fichier CSV.",
            "Crea un file SVG che contiene le statistiche del circuito.\n        Tutti i componenti sono elencati nel file CSV.",
            "Criar arquivo CSV contendo estatísticas do circuito.\n        Todos os components usados serão listados no arquivo CSV.",
        ],
    ),
    (
        "cli_help_stats_dig",
        [
            "File name of the circuit.",
            "电路文件名",
            "Name der Schaltung.",
            "Nombre del archivo del circuito.",
            "Nom de fichier du circuit.",
            "Nome del file del circuito.",
            "Nome do arquivo contendo circuito.",
        ],
    ),
    (
        "cli_help_stats_csv",
        [
            "Name of the CSV file to be created.\\n        If this option is missing, the table is written to stdout.\\n    ",
            "CSV 文件名，如果为空，将写入到标准输出。",
            "Name der Ausgabedatei.\n        Wenn diese Option fehlt, erfolgt eine Ausgabe auf die Konsole.",
            "Nombre del archivo CSV que se va a crear.\n        Si no está indicada esta opción, se escribe la tabla en stdout.",
            "Nom du fichier CSV à créer.\n        Si cette option est manque, la table de vérité est écrite à la sortie standard.",
            "Nome del file CSV da creare. Se questa opzione manca, la tabella è scritta nello standard output.",
            "Nome do arquivo CSV a ser criado.\n        Se essa opção for omitida, a tabela será escrita na saída padrão.",
        ],
    ),
    (
        "cli_errorCreatingStats",
        [
            "Error while creating the stats file!",
            "创建统计文件时遇到错误！",
            "Fehler bei der Erzeugung der CSV Datei!",
            "Error al crear el archivo de estadísticas.",
            "Erreur lors de la création du fichier de statistiques!",
            "Errore durante la creazione dei file di statistica!",
            "Erro ao criar o arquivo com estatísticas!",
        ],
    ),
    (
        "cli_run_noClock",
        [
            "No running clock found in circuit!",
            "",
            "Kein aktivierter Takt in der Schaltung gefunden!",
            "",
            "",
            "",
            "",
        ],
    ),
    (
        "cli_errorRunningCircuit",
        [
            "Error running the circuit!",
            "",
            "Fehler beim Starten der Schaltung!",
            "",
            "",
            "",
            "",
        ],
    ),
    (
        "cli_help_run",
        [
            "Runs a circuit headless.",
            "",
            "Start eine Schaltung headless.",
            "",
            "",
            "",
            "",
        ],
    ),
    (
        "cli_help_run_dig",
        [
            "File name of the circuit.",
            "",
            "Der Dateiname der Schaltung.",
            "",
            "",
            "",
            "",
        ],
    ),
    (
        "err_moreThanOneFastClock",
        [
            "Only one clock component with high frequency is allowed.",
            "仅允许存在一个高频时钟组件。",
            "Es ist nur ein Taktelement mit hoher Frequenz erlaubt.",
            "Sólo se permite un componente de reloj con alta frecuencia.",
            "Seulement un composant d'horloge avec haute fréquence est permise.",
            "Soltanto un componente di clock ad alta frequenza è consentito.",
            "Apenas um componente de clock com alta frequência é permitido.",
        ],
    ),
    (
        "err_circuitContainsNoComponents",
        [
            "The circuit contains no components!",
            "电路没有任何组件！",
            "Die Schaltung enthält keine Bauteile!",
            "¡El circuito no contiene componentes!",
            "Ce circuit ne contient aucun composant!",
            "Il circuito non contiene componenti!",
            "O circuito não contém componentes!",
        ],
    ),
    (
        "err_errorWritingFile_N",
        [
            "Error writing file {0}.",
            "写文件 {0} 时发生错误。",
            "Fehler beim Schreiben der Datei {0}.",
            "Error escribiendo archivo {0}",
            "Erreur lors de l'écriture du fichier {0}",
            "Errore durante la scrittura del file {0}.",
            "Erro ao gravar arquivo {0}",
        ],
    ),
    (
        "err_invalidFileFormat",
        [
            "Invalid file format",
            "文件格式无效",
            "Ungültiges Dateiformat",
            "Formato de archivo no válido",
            "Format de fichier invalide",
            "Formato del file invalido",
            "Formato de arquivo inválido",
        ],
    ),
    (
        "err_tableHasToManyResultColumns",
        [
            "The table has too many columns!",
            "表中包含太多列！",
            "Die Tabelle hat zu viele Spalten!",
            "¡La tabla tiene demasiadas columnas!",
            "La table a trop de colonnes!",
            "La tabella ha troppe colonne!",
            "A tabela tem colunas demais!",
        ],
    ),
    (
        "err_errorExportingZip",
        [
            "Error writing the ZIP file.",
            "创建压缩 zip 时遇到错误。",
            "Fehler beim Schreiben der ZIP-Datei.",
            "Error creando el archivo ZIP.",
            "Erreur lors de l'écriture du fichier ZIP.",
            "Errore durante la scrittura del file ZIP.",
            "Erro ao gravar arquivo compactado (zip).",
        ],
    ),
    (
        "err_noRomFound",
        [
            "No program memory found! The program memory needs to be flagged as such.",
            "未发现程序存储器！",
            "Kein Programmspeicher im Modell gefunden! Ein Programmspeicher muss gewählt werden!",
            "¡No se encontró memoria para el programa! La memoria para el programa necesita estar etiquetada como tal.",
            "Aucune mémoire de programme trouvée! La mémoire du programme doit être identifiée\n        comme telle.",
            "Nessuna memoria del programma trovata! La memoria del programma deve essere etichettata come tale.",
            "Nenhuma memória de programa encontrada! A memória de programa precisa ser indicada como tal.",
        ],
    ),
    (
        "err_errorLoadingRomData",
        [
            "Error loading the program memory.",
            "加载编程数据时出错。",
            "Fehler beim Laden des Programmspeichers.",
            "Error en la carga de la memoria del programa.",
            "Erreur lors du chargement de la mémoire du programme.",
            "Errore durante il caricamento dei dati in ROM.",
            "Erro ao carregar a memória de programa.",
        ],
    ),
    (
        "err_ProgMemLabelsNotDifferent",
        [
            "If programs are to be loaded into several RAMs, all RAMs must have\\n        different names. The lexical order then determines the order of the RAMs.",
            "如果要将程序加载到多个RAM中，则所有RAM必须具有不同的名称。",
            "Wenn Programme in mehrere RAMs geladen werden sollen, müssen alle RAMs\n        unterschiedliche Bezeichnungen haben. Die lexikalische Ordnung legt dann die Reihenfolge der RAMs fest.",
            "Si los programas se van a cargar en varias RAMs, cada una debe tener un nombre diferente.\n\t\tEl orden de las RAMs se establece alfabéticamente.",
            "Si les programmes seront chargés dans plusieurs RAMs, toutes les RAMs\n        doivent avoir\n        des noms différents. L'ordre lexicographique détermine l'ordre des RAMs.",
            "Se i programmi devono essere caricati in più RAM, tutte le RAM devono avere nomi differenti. L'ordine\n        lessicografico determina l'ordine delle RAM.",
            "Se programas serão carregados em várias RAMs, todas deverão ter nomes distintos.\n        A ordem lexicográfica determinará a ordenação das RAMs.",
        ],
    ),
    (
        "err_allMemoriesNeedToHaveTheSameByteWidth",
        [
            "All memories into which data are to be loaded require the same bit width.",
            "所有待加载数据必须具有相同的位宽",
            "Alle Speicher in welche Daten geladen werden sollen, benötigen die selbe Bitbreite.",
            "Todas las memorias en las que se van a cargar datos necesitan el mismo tamaño de bits.",
            "Toutes les mémoires dans lesquelles des données sont\n        chargées doivent avoir la même largeur binaire.",
            "Tutte le memorie dove i dati saranno memorizzati hanno bisogno di un numero di bit uguale.",
            "Todas as memórias em que dados deverão ser carregados requerem a mesma largura de bits.",
        ],
    ),
    (
        "err_noTestData",
        [
            "No test data found.",
            "未发现测试数据。",
            "Keine Testdaten vorhanden.",
            "No hay datos para realizar la prueba.",
            "Aucune donnée de test trouvée.",
            "Nessun dato di test trovato.",
            "Não há dados para testes.",
        ],
    ),
    (
        "msg_testPassed_N",
        [
            "{0} test rows passed",
            "{0} 测试行通过",
            "{0} Testzeilen überprüft",
            "{0} filas del test superadas",
            "{0} lignes de test passées",
            "{0} righe di test passate",
            "{0} linhas de testes aprovadas",
        ],
    ),
    (
        "msg_test_N_Failed",
        [
            "{0} failed",
            "{0} 失败",
            "{0}: Fehler",
            "{0} fallado",
            "{0} échoués",
            "{0} falliti",
            "{0} com falha",
        ],
    ),
    (
        "msg_errorCreatingModel",
        [
            "Error creating the circuit",
            "新建电路时遇到错误",
            "Fehler beim Erzeugen der Schaltung.",
            "Error al crear el circuito",
            "Erreur lors de création du circuit",
            "Errore nella creazione del circuito",
            "Erro ao criar o circuito",
        ],
    ),
    (
        "cli_invalidJobs",
        [
            "Invalid value for --jobs: {0}",
            "--jobs 的值无效：{0}",
            "Ungültiger Wert für --jobs: {0}",
            "Valor no válido para --jobs: {0}",
            "Valeur invalide pour --jobs : {0}",
            "Valore non valido per --jobs: {0}",
            "Valor inválido para --jobs: {0}",
        ],
    ),
    (
        "cli_invalidTimeout",
        [
            "Invalid value for --timeout: {0}",
            "--timeout 的值无效：{0}",
            "Ungültiger Wert für --timeout: {0}",
            "Valor no válido para --timeout: {0}",
            "Valeur invalide pour --timeout : {0}",
            "Valore non valido per --timeout: {0}",
            "Valor inválido para --timeout: {0}",
        ],
    ),
    (
        "cli_invalidReport",
        [
            "Invalid value for --report: {0}",
            "--report 的值无效：{0}",
            "Ungültiger Wert für --report: {0}",
            "Valor no válido para --report: {0}",
            "Valeur invalide pour --report : {0}",
            "Valore non valido per --report: {0}",
            "Valor inválido para --report: {0}",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_LANGS: [Lang; 7] = [
        Lang::En,
        Lang::Zh,
        Lang::De,
        Lang::Es,
        Lang::Fr,
        Lang::It,
        Lang::Pt,
    ];

    #[test]
    fn parses_language_codes() {
        assert_eq!(Lang::from_code("en"), Some(Lang::En));
        assert_eq!(Lang::from_code("EN-us"), Some(Lang::En));
        assert_eq!(Lang::from_code("zh"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("zh-CN"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("zh_CN"), Some(Lang::Zh));
        assert_eq!(Lang::from_code("de"), Some(Lang::De));
        assert_eq!(Lang::from_code("de-AT"), Some(Lang::De));
        assert_eq!(Lang::from_code("es"), Some(Lang::Es));
        assert_eq!(Lang::from_code("es_ES"), Some(Lang::Es));
        assert_eq!(Lang::from_code("fr"), Some(Lang::Fr));
        assert_eq!(Lang::from_code("fr-FR"), Some(Lang::Fr));
        assert_eq!(Lang::from_code("it"), Some(Lang::It));
        assert_eq!(Lang::from_code("it_IT"), Some(Lang::It));
        assert_eq!(Lang::from_code("pt"), Some(Lang::Pt));
        assert_eq!(Lang::from_code("pt-BR"), Some(Lang::Pt));
        assert_eq!(Lang::from_code("ja"), None);
        assert_eq!(Lang::from_code(""), None);
    }

    #[test]
    fn language_codes_roundtrip() {
        for lang in ALL_LANGS {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
        }
    }

    #[test]
    fn english_and_chinese_strings() {
        assert_eq!(
            Lang::En.format("cli_noArgument_N_available", &["foo"]),
            "The argument foo is not defined."
        );
        assert_eq!(
            Lang::Zh.format("cli_noArgument_N_available", &["foo"]),
            "参数 foo 未定义"
        );
        // Missing zh keys fall back to English.
        assert_eq!(
            Lang::Zh.get("cli_run_noClock"),
            "No running clock found in circuit!"
        );
        assert_eq!(Lang::Zh.get("cli_options"), "选项");
    }

    #[test]
    fn german_spanish_french_italian_portuguese_strings() {
        assert_eq!(
            Lang::De.format("cli_noArgument_N_available", &["foo"]),
            "Das Argument foo ist nicht definiert."
        );
        assert_eq!(
            Lang::Es.format("cli_nonOptionalArgumentMissing_N", &["-circ"]),
            "El argumento no-opcional -circ no se encuentra."
        );
        assert_eq!(
            Lang::Fr.format("cli_command_N_hasNoSubCommand_N", &["CLI", "bogus"]),
            "La commande CLI n'a pas de sous-commande bogus."
        );
        assert_eq!(
            Lang::It.format("cli_notABool_N", &["x"]),
            "Il valore x non è un booleano."
        );
        assert_eq!(
            Lang::Pt.format("msg_testPassed_N", &["3"]),
            "3 linhas de testes aprovadas"
        );
        assert_eq!(Lang::De.get("cli_options"), "Optionen:");
        assert_eq!(Lang::Es.get("cli_options"), "Opciones:");
        assert_eq!(Lang::Fr.get("cli_options"), "Options:");
        assert_eq!(Lang::It.get("cli_options"), "Opzioni:");
        assert_eq!(Lang::Pt.get("cli_options"), "Opções:");
        assert_eq!(
            Lang::De.get("cli_run_noClock"),
            "Kein aktivierter Takt in der Schaltung gefunden!"
        );
        // Keys missing in es/fr/it/pt fall back to English (Java loader behavior).
        for lang in [Lang::Es, Lang::Fr, Lang::It, Lang::Pt] {
            assert_eq!(
                lang.get("cli_run_noClock"),
                "No running clock found in circuit!"
            );
            assert_eq!(lang.get("cli_help_run"), "Runs a circuit headless.");
        }
        // Rust-only CLI keys are translated in the five new languages.
        assert_eq!(
            Lang::De.format("cli_invalidJobs", &["0"]),
            "Ungültiger Wert für --jobs: 0"
        );
        assert_eq!(
            Lang::Fr.get("cli_help_svg_LaTeX"),
            "Le texte est inséré en notation LaTeX. Inkscape est requis pour le traitement ultérieur."
        );
        assert_eq!(
            Lang::Pt.get("cli_help_svg_monochrome"),
            "Apenas cores cinzentas são usadas."
        );
    }

    #[test]
    fn placeholders_match_english_for_all_languages() {
        fn placeholders(s: &str) -> Vec<String> {
            let mut out = Vec::new();
            let chars: Vec<char> = s.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                if chars[i] == '{' {
                    let mut j = i + 1;
                    while j < chars.len() && chars[j].is_ascii_digit() {
                        j += 1;
                    }
                    if j > i + 1 && j < chars.len() && chars[j] == '}' {
                        out.push(chars[i + 1..j].iter().collect());
                        i = j + 1;
                        continue;
                    }
                }
                i += 1;
            }
            out.sort();
            out
        }
        for (key, values) in STRINGS {
            let en = placeholders(values[0]);
            for lang in ALL_LANGS {
                let value = lang.get(key);
                assert!(!value.is_empty(), "{} missing for {:?}", key, lang);
                assert_eq!(
                    placeholders(value),
                    en,
                    "placeholder mismatch for {} in {:?}: {}",
                    key,
                    lang,
                    value
                );
            }
        }
    }
}
