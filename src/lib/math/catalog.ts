// The building blocks of the formula builder: what each one is called, the
// words people search for (English and German, plus everyday words like
// "divided by"), and its LaTeX with □ where something still goes.
//
// Keep it free of imports: scripts/formula.test.mjs loads it with node.

/** Marks an empty place in a formula that the next building block fills. */
export const SLOT = "□";

export type Category =
  | "Structures"
  | "Calculus"
  | "Operators"
  | "Relations"
  | "Arrows"
  | "Greek"
  | "Sets and logic"
  | "Letters"
  | "Accents"
  | "Brackets"
  | "Matrices"
  | "Functions"
  | "Templates"
  /** The document's own \newcommands (see macros.ts); not in CATEGORIES. */
  | "Your commands";

export const CATEGORIES: Exclude<Category, "Your commands">[] = [
  "Structures", "Calculus", "Operators", "Relations", "Arrows", "Greek", "Sets and logic",
  "Letters", "Accents", "Brackets", "Matrices", "Functions", "Templates",
];

export interface Block {
  /** Unique, stable (kept in the recently used list). */
  id: string;
  category: Category;
  name: string;
  /** Other words it is found by, separated by spaces. */
  keywords: string;
  latex: string;
}

type Row = [id: string, name: string, keywords: string, latex: string];

const S = SLOT;

const rows: Record<Exclude<Category, "Your commands">, Row[]> = {
  Structures: [
    ["frac", "Fraction", "divided by over quotient ratio bruch geteilt durch quotient teilen", `\\frac{${S}}{${S}}`],
    ["dfrac", "Fraction, full size", "display fraction big bruch groß", `\\dfrac{${S}}{${S}}`],
    ["sup", "Power / superscript", "exponent squared cubed to the power raised hoch potenz quadrat exponent hochgestellt", `${S}^{${S}}`],
    ["sub", "Index / subscript", "subscript lower index tiefgestellt", `${S}_{${S}}`],
    ["subsup", "Index and power", "subscript superscript both index exponent", `${S}_{${S}}^{${S}}`],
    ["sqrt", "Square root", "root radical wurzel quadratwurzel", `\\sqrt{${S}}`],
    ["nroot", "n-th root", "cube root radical nte n-te kubikwurzel dritte wurzel", `\\sqrt[${S}]{${S}}`],
    ["binom", "Binomial coefficient", "choose n over k combinations binomialkoeffizient über", `\\binom{${S}}{${S}}`],
    ["text", "Text in a formula", "words plain text label wörter text normaler", `\\text{${S}}`],
    ["overset", "Symbol over another", "stack above overset darüber", `\\overset{${S}}{${S}}`],
    ["underset", "Symbol under another", "stack below underset darunter", `\\underset{${S}}{${S}}`],
    ["underbrace", "Brace below with note", "underbrace annotate klammer unten geschweifte", `\\underbrace{${S}}_{${S}}`],
    ["overbrace", "Brace above with note", "overbrace annotate klammer oben geschweifte", `\\overbrace{${S}}^{${S}}`],
    ["cases", "Cases", "piecewise if otherwise fallunterscheidung falls wenn sonst stückweise", `\\begin{cases} ${S} & \\text{if } ${S} \\\\ ${S} & \\text{otherwise} \\end{cases}`],
    ["aligned", "Several aligned lines", "align equations lines steps rows mehrere zeilen untereinander ausrichten", `${S} &= ${S} \\\\ &= ${S}`],
    ["boxed", "Box around", "frame boxed highlight rahmen kasten umrahmt", `\\boxed{${S}}`],
  ],
  Calculus: [
    ["sum", "Sum", "sigma summation series summe summenzeichen reihe", `\\sum_{${S}}^{${S}} ${S}`],
    ["prod", "Product", "pi product produkt produktzeichen", `\\prod_{${S}}^{${S}} ${S}`],
    ["int", "Integral", "integrate antiderivative integral integrieren stammfunktion", `\\int_{${S}}^{${S}} ${S} \\,\\mathrm{d}${S}`],
    ["intIndef", "Integral without limits", "indefinite antiderivative unbestimmtes integral", `\\int ${S} \\,\\mathrm{d}${S}`],
    ["iint", "Double integral", "surface area doppelintegral", `\\iint_{${S}} ${S} \\,\\mathrm{d}A`],
    ["iiint", "Triple integral", "volume dreifachintegral", `\\iiint_{${S}} ${S} \\,\\mathrm{d}V`],
    ["oint", "Contour integral", "closed line integral ringintegral kurvenintegral", `\\oint_{${S}} ${S} \\,\\mathrm{d}${S}`],
    ["lim", "Limit", "limit tends approaches limes grenzwert gegen", `\\lim_{${S} \\to ${S}} ${S}`],
    ["deriv", "Derivative", "differentiate d/dx ableitung differenzieren differentialquotient", `\\frac{\\mathrm{d}${S}}{\\mathrm{d}${S}}`],
    ["deriv2", "Second derivative", "d2 second order zweite ableitung", `\\frac{\\mathrm{d}^2${S}}{\\mathrm{d}${S}^2}`],
    ["partial", "Partial derivative", "partial differential partielle ableitung", `\\frac{\\partial ${S}}{\\partial ${S}}`],
    ["prime", "Prime (f′)", "derivative dash strich ableitung", `${S}'`],
    ["dot", "Time derivative (dot)", "newton dot velocity punkt zeitableitung", `\\dot{${S}}`],
    ["nabla", "Nabla / gradient", "gradient del divergence curl nabla gradient", `\\nabla`],
    ["partialSym", "Partial ∂", "partial d rund", `\\partial`],
    ["infty", "Infinity", "infinite unendlich", `\\infty`],
    ["diffD", "Upright d (dx)", "differential dx d", `\\mathrm{d}${S}`],
    ["evalAt", "Evaluated at (|ₐᵇ)", "evaluate bounds substitute ausgewertet einsetzen grenzen", `\\Big|_{${S}}^{${S}}`],
  ],
  Operators: [
    ["plus", "Plus", "add addition plus", `+`],
    ["minus", "Minus", "subtract minus", `-`],
    ["pm", "Plus or minus (±)", "plusminus plus-minus", `\\pm`],
    ["mp", "Minus or plus (∓)", "minusplus", `\\mp`],
    ["times", "Times (×)", "multiply cross product mal kreuz multiplizieren", `\\times`],
    ["cdot", "Times (dot ·)", "multiply dot product mal punkt skalarprodukt", `\\cdot`],
    ["div", "Divided by (÷)", "division geteilt", `\\div`],
    ["ast", "Asterisk / convolution", "star convolution faltung stern", `\\ast`],
    ["circ", "Composition (∘)", "compose after verkettung kringel", `\\circ`],
    ["oplus", "Circled plus (⊕)", "xor direct sum direkte summe", `\\oplus`],
    ["otimes", "Circled times (⊗)", "tensor product tensorprodukt", `\\otimes`],
    ["cdots", "Dots, centred (⋯)", "ellipsis and so on punkte pünktchen", `\\cdots`],
    ["ldots", "Dots, on the line (…)", "ellipsis list punkte", `\\ldots`],
    ["vdots", "Dots, vertical", "vertical ellipsis senkrecht punkte", `\\vdots`],
    ["ddots", "Dots, diagonal", "diagonal ellipsis diagonal punkte", `\\ddots`],
    ["abs", "Absolute value", "modulus magnitude betrag absolutbetrag", `\\left| ${S} \\right|`],
    ["norm", "Norm", "length magnitude norm länge", `\\left\\| ${S} \\right\\|`],
    ["factorial", "Factorial (n!)", "fakultät", `${S}!`],
    ["percent", "Percent", "prozent", `\\%`],
    ["degree", "Degree (°)", "angle temperature grad winkel", `^\\circ`],
  ],
  Relations: [
    ["eq", "Equals", "equal gleich ist gleich", `=`],
    ["neq", "Not equal (≠)", "unequal different ungleich", `\\neq`],
    ["approx", "Approximately (≈)", "about roughly circa ungefähr etwa näherungsweise", `\\approx`],
    ["sim", "Similar (∼)", "tilde distributed as proportional ähnlich verteilt", `\\sim`],
    ["simeq", "Asymptotically equal (≃)", "similar equal", `\\simeq`],
    ["cong", "Congruent (≅)", "isomorphic kongruent isomorph", `\\cong`],
    ["equiv", "Identical (≡)", "equivalent congruence modulo identisch äquivalent", `\\equiv`],
    ["propto", "Proportional to (∝)", "proportional", `\\propto`],
    ["lt", "Less than", "smaller kleiner", `<`],
    ["gt", "Greater than", "bigger larger größer", `>`],
    ["leq", "Less or equal (≤)", "at most smaller kleiner gleich höchstens", `\\leq`],
    ["geq", "Greater or equal (≥)", "at least bigger größer gleich mindestens", `\\geq`],
    ["ll", "Much less (≪)", "much smaller viel kleiner", `\\ll`],
    ["gg", "Much greater (≫)", "much bigger viel größer", `\\gg`],
    ["defeq", "Defined as (:=)", "definition colon equals definiert als", `:=`],
    ["parallel", "Parallel (∥)", "parallel", `\\parallel`],
    ["perp", "Perpendicular (⊥)", "orthogonal senkrecht rechtwinklig", `\\perp`],
    ["mid", "Divides (∣)", "divisor such that teilt teiler", `\\mid`],
  ],
  Arrows: [
    ["to", "Arrow / tends to (→)", "maps to goes to right arrow pfeil gegen strebt", `\\to`],
    ["mapsto", "Maps to (↦)", "function mapping abbildung wird abgebildet", `\\mapsto`],
    ["leftarrow", "Arrow left (←)", "left pfeil links", `\\leftarrow`],
    ["leftrightarrow", "Arrow both ways (↔)", "both pfeil beidseitig", `\\leftrightarrow`],
    ["implies", "Implies (⇒)", "therefore then follows daraus folgt folgt impliziert dann", `\\Rightarrow`],
    ["impliedby", "Is implied by (⇐)", "follows from folgt aus", `\\Leftarrow`],
    ["iff", "If and only if (⇔)", "equivalent iff genau dann wenn äquivalent", `\\Leftrightarrow`],
    ["uparrow", "Arrow up (↑)", "increase rises pfeil hoch steigt", `\\uparrow`],
    ["downarrow", "Arrow down (↓)", "decrease falls pfeil runter fällt", `\\downarrow`],
    ["longrightarrow", "Long arrow (⟶)", "long right lang pfeil", `\\longrightarrow`],
    ["xrightarrow", "Arrow with text above", "reaction labelled arrow beschrifteter pfeil", `\\xrightarrow{${S}}`],
    ["rightleftharpoons", "Equilibrium (⇌)", "reversible reaction gleichgewicht", `\\rightleftharpoons`],
  ],
  Greek: [
    ["alpha", "alpha α", "alpha", `\\alpha`],
    ["beta", "beta β", "beta", `\\beta`],
    ["gamma", "gamma γ", "gamma", `\\gamma`],
    ["delta", "delta δ", "delta", `\\delta`],
    ["epsilon", "epsilon ε", "epsilon varepsilon", `\\varepsilon`],
    ["zeta", "zeta ζ", "zeta", `\\zeta`],
    ["eta", "eta η", "eta", `\\eta`],
    ["theta", "theta θ", "theta angle winkel", `\\theta`],
    ["kappa", "kappa κ", "kappa", `\\kappa`],
    ["lambda", "lambda λ", "lambda wavelength wellenlänge eigenvalue eigenwert", `\\lambda`],
    ["mu", "mu μ", "mu micro mean mittelwert", `\\mu`],
    ["nu", "nu ν", "nu frequency frequenz", `\\nu`],
    ["xi", "xi ξ", "xi", `\\xi`],
    ["pi", "pi π", "pi kreiszahl", `\\pi`],
    ["rho", "rho ρ", "rho density dichte", `\\rho`],
    ["sigma", "sigma σ", "sigma standard deviation standardabweichung", `\\sigma`],
    ["tau", "tau τ", "tau", `\\tau`],
    ["phi", "phi φ", "phi varphi", `\\varphi`],
    ["chi", "chi χ", "chi", `\\chi`],
    ["psi", "psi ψ", "psi wave function wellenfunktion", `\\psi`],
    ["omega", "omega ω", "omega angular frequency kreisfrequenz", `\\omega`],
    ["Gamma", "Gamma Γ (capital)", "gamma groß", `\\Gamma`],
    ["Delta", "Delta Δ (capital)", "delta change difference groß änderung differenz", `\\Delta`],
    ["Theta", "Theta Θ (capital)", "theta groß", `\\Theta`],
    ["Lambda", "Lambda Λ (capital)", "lambda groß", `\\Lambda`],
    ["Pi", "Pi Π (capital)", "pi groß", `\\Pi`],
    ["Sigma", "Sigma Σ (capital)", "sigma groß", `\\Sigma`],
    ["Phi", "Phi Φ (capital)", "phi groß", `\\Phi`],
    ["Psi", "Psi Ψ (capital)", "psi groß", `\\Psi`],
    ["Omega", "Omega Ω (capital)", "omega ohm groß", `\\Omega`],
  ],
  "Sets and logic": [
    ["in", "Element of (∈)", "in member belongs element von ist element enthalten", `\\in`],
    ["notin", "Not an element of (∉)", "not in kein element nicht enthalten", `\\notin`],
    ["subset", "Subset (⊂)", "contained teilmenge enthalten", `\\subset`],
    ["subseteq", "Subset or equal (⊆)", "teilmenge gleich", `\\subseteq`],
    ["cup", "Union (∪)", "or vereinigung", `\\cup`],
    ["cap", "Intersection (∩)", "and schnitt schnittmenge durchschnitt", `\\cap`],
    ["setminus", "Set difference (∖)", "without minus ohne differenzmenge", `\\setminus`],
    ["emptyset", "Empty set (∅)", "null nothing leere menge", `\\emptyset`],
    ["set", "Set { … }", "braces curly menge mengenklammer geschweifte", `\\{ ${S} \\}`],
    ["setBuilder", "Set of all … with …", "set builder such that menge aller mit", `\\{ ${S} \\mid ${S} \\}`],
    ["forall", "For all (∀)", "every each für alle allquantor", `\\forall`],
    ["exists", "There exists (∃)", "some there is es gibt existiert existenzquantor", `\\exists`],
    ["neg", "Not (¬)", "negation nicht", `\\neg`],
    ["land", "And (∧)", "conjunction wedge und", `\\land`],
    ["lor", "Or (∨)", "disjunction vee oder", `\\lor`],
    ["therefore", "Therefore (∴)", "hence also folglich", `\\therefore`],
  ],
  Letters: [
    ["R", "Real numbers ℝ", "reals reelle zahlen doppelstrich", `\\mathbb{R}`],
    ["N", "Natural numbers ℕ", "naturals natürliche zahlen", `\\mathbb{N}`],
    ["Z", "Integers ℤ", "whole numbers ganze zahlen", `\\mathbb{Z}`],
    ["Q", "Rational numbers ℚ", "fractions rationale zahlen", `\\mathbb{Q}`],
    ["C", "Complex numbers ℂ", "complex komplexe zahlen", `\\mathbb{C}`],
    ["mathbb", "Double-struck letter", "blackboard bold doppelstrich", `\\mathbb{${S}}`],
    ["mathcal", "Script letter", "calligraphic curly schreibschrift kalligraphisch", `\\mathcal{${S}}`],
    ["mathbf", "Bold letter", "bold vector matrix fett", `\\mathbf{${S}}`],
    ["mathrm", "Upright letters", "roman upright units aufrecht gerade einheit", `\\mathrm{${S}}`],
    ["hbar", "h-bar ℏ", "planck reduced plancksches wirkungsquantum", `\\hbar`],
    ["ell", "Script l (ℓ)", "ell length", `\\ell`],
    ["euler", "e (Euler's number)", "e exponential eulersche zahl", `\\mathrm{e}`],
    ["imag", "i (imaginary unit)", "imaginary imaginäre einheit", `\\mathrm{i}`],
    ["aleph", "Aleph ℵ", "cardinal aleph", `\\aleph`],
  ],
  Accents: [
    ["vec", "Vector arrow", "vector arrow above vektor pfeil drüber", `\\vec{${S}}`],
    ["hat", "Hat", "estimate unit vector caret dach schätzer", `\\hat{${S}}`],
    ["bar", "Bar", "mean average conjugate strich mittelwert quer", `\\bar{${S}}`],
    ["overline", "Line above", "overline conjugate complement lang strich oben", `\\overline{${S}}`],
    ["underline", "Line below", "underline unterstrichen", `\\underline{${S}}`],
    ["tilde", "Tilde", "tilde wave welle", `\\tilde{${S}}`],
    ["ddot", "Two dots (acceleration)", "second time derivative acceleration zwei punkte beschleunigung", `\\ddot{${S}}`],
    ["widehat", "Wide hat", "fourier transform breites dach", `\\widehat{${S}}`],
    ["overrightarrow", "Long arrow above", "vector ab segment langer pfeil vektor", `\\overrightarrow{${S}}`],
  ],
  Brackets: [
    ["paren", "Parentheses ( ), growing", "round brackets klammern runde", `\\left( ${S} \\right)`],
    ["bracket", "Square brackets [ ]", "eckige klammern", `\\left[ ${S} \\right]`],
    ["brace", "Curly braces { }", "geschweifte klammern", `\\left\\{ ${S} \\right\\}`],
    ["angle", "Angle brackets ⟨ ⟩", "inner product bra ket spitze klammern skalarprodukt", `\\left\\langle ${S} \\right\\rangle`],
    ["floor", "Floor ⌊ ⌋", "round down abrunden gaußklammer", `\\left\\lfloor ${S} \\right\\rfloor`],
    ["ceil", "Ceiling ⌈ ⌉", "round up aufrunden", `\\left\\lceil ${S} \\right\\rceil`],
    ["interval", "Interval [a, b]", "closed interval intervall geschlossen", `\\left[ ${S}, ${S} \\right]`],
  ],
  Matrices: [
    ["pmatrix", "Matrix 2×2 ( )", "matrix round parentheses matrix runde klammern", `\\begin{pmatrix} ${S} & ${S} \\\\ ${S} & ${S} \\end{pmatrix}`],
    ["pmatrix3", "Matrix 3×3 ( )", "matrix three drei", `\\begin{pmatrix} ${S} & ${S} & ${S} \\\\ ${S} & ${S} & ${S} \\\\ ${S} & ${S} & ${S} \\end{pmatrix}`],
    ["bmatrix", "Matrix 2×2 [ ]", "matrix square brackets eckige", `\\begin{bmatrix} ${S} & ${S} \\\\ ${S} & ${S} \\end{bmatrix}`],
    ["vmatrix", "Determinant | |", "determinant det determinante", `\\begin{vmatrix} ${S} & ${S} \\\\ ${S} & ${S} \\end{vmatrix}`],
    ["colvec", "Column vector", "vector column spaltenvektor vektor", `\\begin{pmatrix} ${S} \\\\ ${S} \\\\ ${S} \\end{pmatrix}`],
    ["nmatrix", "Matrix n×n with dots", "general matrix entries allgemeine matrix punkte", `\\begin{pmatrix} a_{11} & \\cdots & a_{1n} \\\\ \\vdots & \\ddots & \\vdots \\\\ a_{m1} & \\cdots & a_{mn} \\end{pmatrix}`],
    ["transpose", "Transpose (ᵀ)", "transposed transponiert", `${S}^{\\mathsf{T}}`],
    ["inverse", "Inverse (⁻¹)", "inverse inverse umkehr", `${S}^{-1}`],
  ],
  Functions: [
    ["sin", "sine", "sin sinus trigonometry", `\\sin`],
    ["cos", "cosine", "cos kosinus cosinus", `\\cos`],
    ["tan", "tangent", "tan tangens", `\\tan`],
    ["arcsin", "arcsine", "inverse sine arkussinus", `\\arcsin`],
    ["log", "Logarithm", "log logarithmus", `\\log`],
    ["logb", "Logarithm to a base", "log base basis logarithmus zur basis", `\\log_{${S}}`],
    ["ln", "Natural logarithm", "ln natürlicher logarithmus", `\\ln`],
    ["exp", "Exponential", "exp e to the exponentialfunktion", `\\exp`],
    ["epow", "e to the power", "exponential e hoch", `\\mathrm{e}^{${S}}`],
    ["max", "Maximum", "max maximum", `\\max`],
    ["min", "Minimum", "min minimum", `\\min`],
    ["argmax", "argmax", "arg max argument maximum", `\\operatorname*{arg\\,max}_{${S}}`],
    ["det", "Determinant (det)", "det determinante", `\\det`],
    ["func", "Function f(x)", "function value funktion", `${S}(${S})`],
    ["funcDef", "Function f: A → B", "mapping domain codomain abbildung definitionsbereich", `${S} \\colon ${S} \\to ${S}`],
    ["operatorname", "Your own operator name", "custom operator name operator eigener", `\\operatorname{${S}}`],
    ["mod", "Modulo", "mod remainder rest modulo", `\\bmod`],
  ],
  Templates: [
    ["quadratic", "Quadratic formula", "abc formula roots mitternachtsformel abc-formel quadratische gleichung nullstellen", `x_{1,2} = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}`],
    ["pq", "pq formula", "pq-formel quadratische nullstellen", `x_{1,2} = -\\frac{p}{2} \\pm \\sqrt{\\left(\\frac{p}{2}\\right)^2 - q}`],
    ["pythagoras", "Pythagorean theorem", "triangle hypotenuse satz des pythagoras dreieck", `a^2 + b^2 = c^2`],
    ["binomialThm", "Binomial theorem", "expand power binomischer lehrsatz", `(a+b)^n = \\sum_{k=0}^{n} \\binom{n}{k} a^{n-k} b^k`],
    ["euler", "Euler's identity", "e pi i eulersche identität", `\\mathrm{e}^{\\mathrm{i}\\pi} + 1 = 0`],
    ["gauss", "Normal distribution", "gaussian bell curve density normalverteilung gauß glockenkurve dichte", `f(x) = \\frac{1}{\\sigma\\sqrt{2\\pi}} \\, \\mathrm{e}^{-\\frac{(x-\\mu)^2}{2\\sigma^2}}`],
    ["mean", "Mean", "average arithmetic mittelwert durchschnitt arithmetisches mittel", `\\bar{x} = \\frac{1}{n} \\sum_{i=1}^{n} x_i`],
    ["variance", "Variance", "spread varianz streuung", `\\sigma^2 = \\frac{1}{n} \\sum_{i=1}^{n} (x_i - \\bar{x})^2`],
    ["derivDef", "Definition of the derivative", "difference quotient limit differenzenquotient ableitung definition", `f'(x) = \\lim_{h \\to 0} \\frac{f(x+h) - f(x)}{h}`],
    ["taylor", "Taylor series", "expansion taylorreihe entwicklung", `f(x) = \\sum_{n=0}^{\\infty} \\frac{f^{(n)}(a)}{n!} (x-a)^n`],
    ["geomSeries", "Geometric series", "geometrische reihe", `\\sum_{k=0}^{\\infty} q^k = \\frac{1}{1-q}`],
    ["bayes", "Bayes' theorem", "conditional probability satz von bayes bedingte wahrscheinlichkeit", `P(A \\mid B) = \\frac{P(B \\mid A) \\, P(A)}{P(B)}`],
    ["emc2", "Mass–energy equivalence", "einstein relativity energie masse", `E = mc^2`],
    ["newton2", "Newton's second law", "force mass acceleration kraft masse beschleunigung", `\\vec{F} = m \\vec{a}`],
    ["piecewiseAbs", "Absolute value, by cases", "abs betrag fallunterscheidung", `|x| = \\begin{cases} x & \\text{if } x \\geq 0 \\\\ -x & \\text{if } x < 0 \\end{cases}`],
    ["linsys", "System of equations", "linear system gleichungssystem lineares", `\\begin{cases} ${S} x + ${S} y = ${S} \\\\ ${S} x + ${S} y = ${S} \\end{cases}`],
  ],
};

export const BLOCKS: Block[] = CATEGORIES.flatMap((category) =>
  rows[category].map(([id, name, keywords, latex]) => ({ id: `${category === "Templates" ? "t:" : ""}${id}`, category, name, keywords, latex })),
);
