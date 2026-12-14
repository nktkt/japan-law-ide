// Built-in Japanese Legal Reading UX Knowledge Base:
// 1) 130+ Legal Drafting & Substantive Legal Term Explanations (法律特有語・法制執務辞書)
// 2) 70+ Legislative Omitted-Okurigana Completion Map (法令送り仮名補完マップ)
// 3) 115+ Difficult Legal Kanji Furigana/Ruby Map (難読法律漢字ふりがなマップ)

export type LegalTermCategory =
  | '法制執務'
  | '接続・範囲'
  | '時間・期限'
  | '民法・契約'
  | '担保・債権'
  | '会社・労働'
  | '刑事・制裁'
  | '行政・手続'
  | '訴訟・紛争';

export interface LegalTermEntry {
  term: string;
  reading: string;
  category: LegalTermCategory;
  shortSummary: string;
  everydayDiff?: string;
  contrastTerm?: string;
  example?: string;
}

export interface OkuriganaSegment {
  text: string;
  hint?: boolean;
}

export const LEGAL_TERM_EXPLANATIONS: readonly LegalTermEntry[] = [
  // --- 法制執務・基本ルール ---
  {
    term: 'みなす',
    reading: 'みなす',
    category: '法制執務',
    shortSummary: '本来異なる性質のものを、法律上「同じもの」として扱い、反証による覆しを許さない効果（擬制）。',
    everydayDiff: '日常の「～と考える」と異なり、裁判で反対の事実を証明しても結論を覆せません。',
    contrastTerm: '推定する',
    example: '「…とみなす」＝反証不可の法的擬制',
  },
  {
    term: '推定する',
    reading: 'すいていする',
    category: '法制執務',
    shortSummary: '一応ある事実や法律関係が存在すると仮に判断する規定。反対の証拠（反証）を出せば覆せる。',
    everydayDiff: '単なる推測ではなく、立証責任を相手方に転換する強力な法的効果を持ちます。',
    contrastTerm: 'みなす',
    example: '「…と推定する」＝反証があれば覆る',
  },
  {
    term: 'ただし',
    reading: 'ただし',
    category: '法制執務',
    shortSummary: '直前の原則規定（本文）に対して、例外・制限・条件を付け加える「ただし書」の導入語。',
    everydayDiff: '実務では原則（本文）よりも「ただし書」に例外や重要要件が隠れていることが極めて多いです。',
    contrastTerm: 'この限りでない',
    example: '「ただし、やむを得ない事由があるときは、この限りでない。」',
  },
  {
    term: 'この限りでない',
    reading: 'このかぎりでない',
    category: '法制執務',
    shortSummary: '直前に述べられた本文のルール（原則）を、その例外場面には適用しないことを示す定型句。',
    everydayDiff: '「制限しない」ではなく、「直前の原則規定の適用除外とする」という意味です。',
    contrastTerm: '妨げない',
    example: '「ただし、本人の同意があるときは、この限りでない。」',
  },
  {
    term: '妨げない',
    reading: 'さまたげない',
    category: '法制執務',
    shortSummary: 'ある規定があっても、別の行為や権利行使を禁止・排除するものではないと確認する表現。',
    everydayDiff: '「邪魔しない」ではなく、「～してもよい／別途行使できる」という許容・両立を示します。',
    contrastTerm: 'この限りでない',
    example: '「損害賠償の請求を妨げない。」',
  },
  {
    term: '準用',
    reading: 'じゅんよう',
    category: '法制執務',
    shortSummary: 'ある事項の規定を、性質の似た別の事項に必要な修正（読替え）を加えた上で当てはめること。',
    everydayDiff: '条文の重複を避ける法制技術。そのまま適用される「適用」とは異なり、文脈に合わせて読み替えます。',
    contrastTerm: '読み替える / 例による',
    example: '「前条の規定は、…について準用する。」',
  },
  {
    term: '読み替える',
    reading: 'よみかえる',
    category: '法制執務',
    shortSummary: '準用や特例適用の際に、元の条文中の特定語句を別の語句に機械的に置き換えて読む指示。',
    contrastTerm: '準用',
    example: '「『使用者』とあるのは『派遣先』と読み替えるものとする。」',
  },
  {
    term: '例による',
    reading: 'れいによる',
    category: '法制執務',
    shortSummary: '個別の条文ではなく、別の制度や手続の仕組み全体を丸ごと包括的に引き写して適用すること。',
    everydayDiff: '特定条文を引く「準用」より範囲が広く、関連政省令や運用枠組みまで含めて依拠します。',
    contrastTerm: '準用',
    example: '「国税滞納処分の例により徴収することができる。」',
  },
  {
    term: '附則',
    reading: 'ふそく',
    category: '法制執務',
    shortSummary: '法令の本則の末尾に置かれ、施行期日・経過措置・既存法令の改正などを定める付随規定。',
    everydayDiff: '「おまけ」ではなく、いつから新法が効くか・旧契約に適用されるかを決める超重要部分です。',
    contrastTerm: '本則',
  },
  {
    term: '施行',
    reading: 'しこう',
    category: '法制執務',
    shortSummary: '公布された法令の効力が現実に発生し、国民や行政機関に対して適用され始めること。',
    everydayDiff: '「公布」（発表）とは別。公布から数か月〜数年後に施行されることがよくあります。',
    contrastTerm: '公布',
  },
  {
    term: '公布',
    reading: 'こうふ',
    category: '法制執務',
    shortSummary: '成立した法令を官報に掲載して広く一般に知らせること。これだけでは原則まだ効力は生じない。',
    contrastTerm: '施行',
  },
  {
    term: '政令',
    reading: 'せいれい',
    category: '法制執務',
    shortSummary: '憲法および法律の規定を実施するため、または法律の委任に基づいて内閣が制定する命令。',
    contrastTerm: '省令',
  },
  {
    term: '省令',
    reading: 'しょうれい',
    category: '法制執務',
    shortSummary: '法律や政令を実施するため、または委任に基づいて各大臣（厚生労働大臣等）が発する命令。',
    contrastTerm: '政令',
  },
  {
    term: '主務大臣',
    reading: 'しゅむだいじん',
    category: '法制執務',
    shortSummary: 'その法令の事項を所管する担当大臣。複数省庁にまたがる法令で頻繁に用いられる。',
  },
  {
    term: '電磁的記録',
    reading: 'でんじてききろく',
    category: '法制執務',
    shortSummary: '電子的方式・磁気的方式など人の知覚では認識できない方式で作られ、電子計算機で処理される記録（データ・ファイル）。',
  },
  {
    term: '強行規定',
    reading: 'きょうこうきてい',
    category: '法制執務',
    shortSummary: '当事者の合意によっても排除・変更できず、違反する契約条項が無効となる強制的な規定。',
    contrastTerm: '任意規定',
  },
  {
    term: '任意規定',
    reading: 'にんいきてい',
    category: '法制執務',
    shortSummary: '当事者が別段の合意をすればそちらが優先され、合意がない場合に補充的に適用される規定。',
    contrastTerm: '強行規定',
  },
  {
    term: '遡及',
    reading: 'そきゅう',
    category: '法制執務',
    shortSummary: '法律や行為の効力を、成立・施行時点より過去の時点にさかのぼって生じさせること。',
    example: '取消しの遡及効（初めから無効であったものとみなす）',
  },

  // --- 接続・範囲・条件 ---
  {
    term: '及び',
    reading: 'および',
    category: '接続・範囲',
    shortSummary: '複数の語句を並列的につなぐ接続詞（AND）。二段階の並列があるときは小さい結びつきに使う。',
    everydayDiff: '大グループを「並びに」、小グループを「及び」で結ぶ厳格な階層ルールがあります。',
    contrastTerm: '並びに',
    example: '「A並びにB及びC」＝ A + (B & C)',
  },
  {
    term: '並びに',
    reading: 'ならびに',
    category: '接続・範囲',
    shortSummary: '並列的接続詞（AND）のうち、階層がある場合に「大きな結びつき」をつなぐために用いる。',
    everydayDiff: '単なる「及び」の言い換えではなく、括弧構造の階層を示すサインです。',
    contrastTerm: '及び',
    example: '「A及びB並びにC及びD」＝ (A & B) + (C & D)',
  },
  {
    term: '又は',
    reading: 'または',
    category: '接続・範囲',
    shortSummary: '選択的接続詞（OR）。階層があるときは「大きな選択肢の区切り」に用いる。',
    everydayDiff: '「及び／並びに」とは逆に、「又は」が大きい区切り、「若しくは」が小さい区切りです。',
    contrastTerm: '若しくは',
    example: '「A若しくはB又はC」＝ (A or B) OR C',
  },
  {
    term: '若しくは',
    reading: 'もしくは',
    category: '接続・範囲',
    shortSummary: '選択的接続詞（OR）のうち、二段階の選択がある場合に「小さな選択肢の結びつき」に用いる。',
    everydayDiff: '単独では使わず、必ず上位に「又は」が存在する入れ子構造で使われます。',
    contrastTerm: '又は',
  },
  {
    term: '以上',
    reading: 'いじょう',
    category: '接続・範囲',
    shortSummary: '基準となる数値・時点を「含んで」それより多い／大きい／後であること（≧）。',
    everydayDiff: '「10以上」は10を含みます。含まない場合は「超える」を使います。',
    contrastTerm: '超える',
  },
  {
    term: '以下',
    reading: 'いか',
    category: '接続・範囲',
    shortSummary: '基準となる数値・時点を「含んで」それより少ない／小さい／前であること（≦）。',
    everydayDiff: '「10以下」は10を含みます。含まない場合は「未満」を使います。',
    contrastTerm: '未満',
  },
  {
    term: '超える',
    reading: 'こえる',
    category: '接続・範囲',
    shortSummary: '基準となる数値・時点を「含まず」に、それより上回ること（＞）。',
    contrastTerm: '以上',
    example: '「10万円を超える」＝10万円ちょうどは含まない',
  },
  {
    term: '未満',
    reading: 'みまん',
    category: '接続・範囲',
    shortSummary: '基準となる数値・時点を「含まず」に、それより下回ること（＜）。',
    contrastTerm: '以下',
    example: '「18歳未満」＝18歳は含まない',
  },
  {
    term: 'その他',
    reading: 'そのた',
    category: '接続・範囲',
    shortSummary: '前の語句と後の語句を「並列関係」でつなぐ表現（「の」が付かない）。',
    everydayDiff: '「Aその他B」は A と B が並列。「その他の」と意味（包含関係）が明確に異なります。',
    contrastTerm: 'その他の',
    example: '「国、地方公共団体その他法令により…」',
  },
  {
    term: 'その他の',
    reading: 'そのたの',
    category: '接続・範囲',
    shortSummary: '前の語句を後の語句の「例示（包含関係）」としてつなぐ表現（「の」が付く）。',
    everydayDiff: '「Aその他のB」は「Aを含めた広義のB全体」を指します。',
    contrastTerm: 'その他',
    example: '「賃金、労働時間その他の労働条件」＝賃金等も労働条件の例示',
  },
  {
    term: '場合',
    reading: 'ばあい',
    category: '接続・範囲',
    shortSummary: '仮定条件を表す語。条件が二重になるときは「大きな条件」に「場合」、「小さな条件」に「とき」を使う。',
    contrastTerm: 'とき',
    example: '「…した場合において、…であるときは」',
  },
  {
    term: 'とき',
    reading: 'とき',
    category: '接続・範囲',
    shortSummary: '仮定条件を表す語（ひらがな表記）。「場合」と併用するときは内側の細かな条件を示す。',
    everydayDiff: '漢字の「時」は時点・時刻を指し、ひらがなの「とき」は条件（if）を指します。',
    contrastTerm: '場合',
  },

  // --- 時間・期限 ---
  {
    term: '直ちに',
    reading: 'ただちに',
    category: '時間・期限',
    shortSummary: '時間的即時性が最も強い表現。いかなる事情があっても遅れは許されず、即座に行う義務。',
    everydayDiff: '緊急度の順位は「直ちに ＞ 速やかに ＞ 遅滞なく」と厳格に使い分けられます。',
    contrastTerm: '速やかに / 遅滞なく',
  },
  {
    term: '速やかに',
    reading: 'すみやかに',
    category: '時間・期限',
    shortSummary: '可能な限り早く行うべきことを求める訓示的表現。「直ちに」ほど絶対的ではないが迅速性が求められる。',
    contrastTerm: '直ちに / 遅滞なく',
  },
  {
    term: '遅滞なく',
    reading: 'ちたいなく',
    category: '時間・期限',
    shortSummary: '正当または合理的な理由による遅れは許容されるが、事情の許す限り最も早く行うべきこと。',
    everydayDiff: '3段階の即時性表現のうち、合理的理由の考慮余地が最も広い語です。',
    contrastTerm: '直ちに / 速やかに',
  },
  {
    term: '時効',
    reading: 'じこう',
    category: '時間・期限',
    shortSummary: '一定期間の経過により権利を取得（取得時効）または消滅（消滅時効）させる制度。完成猶予・更新・援用がある。',
    contrastTerm: '除斥期間',
  },
  {
    term: '除斥期間',
    reading: 'じょせききかん',
    category: '時間・期限',
    shortSummary: '法律関係を速やかに確定させるため、権利の存続期間を画一的に区切る期間。原則として中断・更新がない。',
    everydayDiff: '時効と異なり、当事者の主張（援用）がなくても期間満了で当然に権利が消滅します。',
    contrastTerm: '時効',
  },

  // --- 民法・契約・意思表示 ---
  {
    term: '善意',
    reading: 'ぜんい',
    category: '民法・契約',
    shortSummary: 'ある特定の事実を「知らないこと」。道徳的な親切さや良心の意味は一切含まない。',
    everydayDiff: '日常の「親切・善心」とは全く別！法律では「知らなかった」という意味のみです。',
    contrastTerm: '悪意',
    example: '「善意の第三者に対抗することができない。」',
  },
  {
    term: '悪意',
    reading: 'あくい',
    category: '民法・契約',
    shortSummary: 'ある特定の事実を「知っていること」。嫌がらせや害意の意味は原則含まない。',
    everydayDiff: '日常の「意地悪・害意」ではなく、単に「事情を知っていた」という意味です。',
    contrastTerm: '善意',
  },
  {
    term: '故意',
    reading: 'こい',
    category: '民法・契約',
    shortSummary: '結果の発生を認識しつつ、あえてその行為を行う心理状態（わざと行うこと）。',
    contrastTerm: '過失 / 重過失',
  },
  {
    term: '過失',
    reading: 'かしつ',
    category: '民法・契約',
    shortSummary: '結果を予見し回避すべき注意義務に違反した不注意の状態。',
    contrastTerm: '故意 / 重過失',
  },
  {
    term: '重過失',
    reading: 'じゅうかしつ',
    category: '民法・契約',
    shortSummary: 'わずかな注意を払えば容易に予見・回避できたにもかかわらず、漫然と看過した著しい注意義務違反。',
    contrastTerm: '過失',
  },
  {
    term: '無効',
    reading: 'むこう',
    category: '民法・契約',
    shortSummary: '法律行為が成立した当初から当然に何の法的効力も生じないこと。誰からでも主張できるのが原則。',
    everydayDiff: '「取消し」と違い、取り消す意思表示をしなくても最初から効力がありません。',
    contrastTerm: '取消し',
  },
  {
    term: '取消し',
    reading: 'とりけし',
    category: '民法・契約',
    shortSummary: '一応有効に成立した法律行為の効力を、取消権者の意思表示によって行為時にさかのぼって消滅させること。',
    contrastTerm: '無効 / 撤回',
  },
  {
    term: '撤回',
    reading: 'てっかい',
    category: '民法・契約',
    shortSummary: 'まだ完全な効力が生じていない意思表示や行政処分について、将来に向かって効力を失わせること。',
    everydayDiff: '過去にさかのぼる「取消し」と異なり、原則として将来に向かって効力を止めます。',
    contrastTerm: '取消し',
  },
  {
    term: '解除',
    reading: 'かいじょ',
    category: '民法・契約',
    shortSummary: '契約当事者の一方の意思表示により、有効に成立した契約をさかのぼって消滅させ、原状回復義務を生じさせること。',
    contrastTerm: '解約',
  },
  {
    term: '解約',
    reading: 'かいやく',
    category: '民法・契約',
    shortSummary: '賃貸借や雇用などの継続的契約を、将来に向かって終了させること（過去にさかのぼらない）。',
    contrastTerm: '解除',
  },
  {
    term: '原状回復',
    reading: 'げんじょうかいふく',
    category: '民法・契約',
    shortSummary: '契約解除や不法行為などがあった場合に、行為前の元の状態に戻す義務。',
  },
  {
    term: '不法行為',
    reading: 'ふほうこうい',
    category: '民法・契約',
    shortSummary: '故意または過失によって他人の権利や法律上保護される利益を違法に侵害し、損害賠償責任を生じさせる行為（民法709条）。',
    contrastTerm: '債務不履行',
  },
  {
    term: '債務不履行',
    reading: 'さいむふりこう',
    category: '民法・契約',
    shortSummary: '契約等で負った義務（債務）を、履行遅滞・履行不能・不完全履行により約束どおり果たさないこと。',
    contrastTerm: '不法行為',
  },
  {
    term: '公序良俗',
    reading: 'こうじょりょうぞく',
    category: '民法・契約',
    shortSummary: '「公の秩序または善良の風俗」の略。これに反する法律行為は無効となる（民法90条）。',
  },
  {
    term: '信義誠実',
    reading: 'しんぎせいじつ',
    category: '民法・契約',
    shortSummary: '権利の行使と義務の履行は、相手方の信頼を裏切らないよう誠実に行うべきとする民法の大原則（信義則・民法1条2項）。',
  },
  {
    term: '対抗',
    reading: 'たいこう',
    category: '民法・契約',
    shortSummary: '当事者間で成立した権利関係（所有権移転や賃借権等）を、第三者に対しても法的に主張できること。',
    everydayDiff: '日常の「対立して戦う」ではなく、「第三者に権利を主張できる（登記・引渡し等の具備）」の意味です。',
    example: '「登記をしなければ、第三者に対抗することができない。」',
  },
  {
    term: '追認',
    reading: 'ついにん',
    category: '民法・契約',
    shortSummary: '取り消せる行為や無権代理行為について、あとから本人が承認し、確定的に有効と認めること。',
  },
  {
    term: '催告',
    reading: 'さいこく',
    category: '民法・契約',
    shortSummary: '相手方に対して一定の行為（履行や返答など）をするよう公式に促し、法的効果の前提を作る通知。',
  },
  {
    term: '瑕疵',
    reading: 'かし',
    category: '民法・契約',
    shortSummary: '目的物や手続に本来備わっているべき品質・性能・要件が欠けている欠陥・不備のこと（現行民法では多くが「契約不適合」に改称）。',
  },
  {
    term: '錯誤',
    reading: 'さくご',
    category: '民法・契約',
    shortSummary: '意思表示に対応する真意を欠く勘違い・思い違い。重要な錯誤は法律行為を取り消せる（民法95条）。',
  },
  {
    term: '詐欺',
    reading: 'さぎ',
    category: '民法・契約',
    shortSummary: '相手をだまして錯誤に陥れ、意思表示をさせる行為。民法上は取消事由、刑法上は犯罪。',
    contrastTerm: '強迫',
  },
  {
    term: '強迫',
    reading: 'きょうはく',
    category: '民法・契約',
    shortSummary: '相手に害悪を告知して畏怖させ、意思表示を強制すること。民法上は取消事由となる。',
    everydayDiff: '刑法の「脅迫」と漢字が異なり、民法では「強迫」と書きます。',
    contrastTerm: '詐欺',
  },
  {
    term: '心裡留保',
    reading: 'しんりりゅうほ',
    category: '民法・契約',
    shortSummary: '表意者が真意ではないと知りながらする意思表示（冗談など）。原則有効だが、相手が知っていた・知り得た場合は無効。',
  },
  {
    term: '虚偽表示',
    reading: 'きょぎひょうじ',
    category: '民法・契約',
    shortSummary: '相手方と通じて行う真意でない仮装の意思表示（通謀虚偽表示）。当事者間では無効だが善意の第三者には対抗不可。',
  },
  {
    term: '代理',
    reading: 'だいり',
    category: '民法・契約',
    shortSummary: '代理人が本人のために意思表示を行い、その法的効果を直接本人に帰属させる制度。',
  },
  {
    term: '無権代理',
    reading: 'むけんだいり',
    category: '民法・契約',
    shortSummary: '代理権がないのに代理人と称して行った行為。本人が追認しない限り本人に効力は及ばない。',
    contrastTerm: '表見代理',
  },
  {
    term: '表見代理',
    reading: 'ひょうけんだいり',
    category: '民法・契約',
    shortSummary: '無権代理であっても、本人に帰責事由があり相手方が正当に代理権を信じた場合に、本人へ責任を帰属させる取引保護制度。',
    contrastTerm: '無権代理',
  },
  {
    term: '親権',
    reading: 'しんけん',
    category: '民法・契約',
    shortSummary: '成年に達しない子に対して父母が行う、身上監護および財産管理の権利義務。',
  },
  {
    term: '後見',
    reading: 'こうけん',
    category: '民法・契約',
    shortSummary: '未成年者に親権者がいない場合や、判断能力を欠く常況にある成年者（成年後見）を法的に保護・支援する制度。',
  },
  {
    term: '遺留分',
    reading: 'いりゅうぶん',
    category: '民法・契約',
    shortSummary: '兄弟姉妹以外の法定相続人に最低限保障されている遺産の取得割合。遺言によっても侵害できない。',
  },
  {
    term: '法定相続分',
    reading: 'ほうていそうぞくぶん',
    category: '民法・契約',
    shortSummary: '遺言がない場合に、民法が定める各相続人の遺産承継割合。',
  },
  {
    term: '損害賠償',
    reading: 'そんがいばいしょう',
    category: '民法・契約',
    shortSummary: '違法な行為や契約違反によって他人に生じさせた損害を、原則として金銭で填補する責任。',
  },
  {
    term: '慰謝料',
    reading: 'いしゃりょう',
    category: '民法・契約',
    shortSummary: '生命・身体・名誉・プライバシー侵害等によって生じた「精神的苦痛」に対する損害賠償金。',
  },
  {
    term: '遅延損害金',
    reading: 'ちえんそんがいきん',
    category: '民法・契約',
    shortSummary: '金銭債務の支払期日に遅れた場合に、法定利率または約定利率で発生する損害賠償金。',
  },

  // --- 担保・債権 ---
  {
    term: '相殺',
    reading: 'そうさい',
    category: '担保・債権',
    shortSummary: '当事者双方が互いに同種の債権を有するとき、一方の意思表示で対当額を差し引いて消滅させること。',
    everydayDiff: '法律用語では「そうさつ」ではなく「そうさい」と読みます。',
  },
  {
    term: '弁済',
    reading: 'べんさい',
    category: '担保・債権',
    shortSummary: '債務者が債務の本旨に従って給付（支払い・引渡し等）を実現し、債権を消滅させること。',
  },
  {
    term: '供託',
    reading: 'きょうたく',
    category: '担保・債権',
    shortSummary: '債権者が受領を拒む場合や債権者不明の場合に、法務局（供託所）に金銭等を預けて債務を免れる手続。',
  },
  {
    term: '求償',
    reading: 'きゅうしょう',
    category: '担保・債権',
    shortSummary: '他人のために債務を弁済した者（保証人・連帯債務者等）が、本来の負担者に対して立替分の返還を請求すること。',
  },
  {
    term: '代位',
    reading: 'だいい',
    category: '担保・債権',
    shortSummary: '第三者が他人の法的地位に代わって権利を行使・取得すること（債権者代位権・弁済による代位など）。',
  },
  {
    term: '詐害行為',
    reading: 'さがいこうい',
    category: '担保・債権',
    shortSummary: '債務者が債権者を害することを知りながら財産を減少させる行為。債権者は裁判所に取消しを請求できる。',
  },
  {
    term: '混同',
    reading: 'こんどう',
    category: '担保・債権',
    shortSummary: '相対立する二つの法的地位（債権者と債務者、所有権と制限物権など）が同一人に帰属し、原則として権利が消滅すること。',
  },
  {
    term: '留置権',
    reading: 'りゅうちけん',
    category: '担保・債権',
    shortSummary: '他人の物の占有者が、その物に関して生じた債権の弁済を受けるまで、その物を手元に留め置ける法定担保物権。',
  },
  {
    term: '先取特権',
    reading: 'さきどりとっけん',
    category: '担保・債権',
    shortSummary: '法律が定める特殊な債権（賃金債権など）を持つ者が、他の債権者に優先して弁済を受けられる法定担保物権。',
  },
  {
    term: '質権',
    reading: 'しちけん',
    category: '担保・債権',
    shortSummary: '債権の担保として債務者等から目的物の占有を受け、弁済がないときに優先弁済を受ける約定担保物権。',
    contrastTerm: '抵当権',
  },
  {
    term: '抵当権',
    reading: 'ていとうけん',
    category: '担保・債権',
    shortSummary: '不動産等の占有を債務者に残したまま担保に設定し、債務不履行時に競売等から優先弁済を受ける担保物権。',
    contrastTerm: '質権',
  },
  {
    term: '連帯債務',
    reading: 'れんたいさいむ',
    category: '担保・債権',
    shortSummary: '数人の債務者が同一の給付について各自独立して全部の履行義務を負い、誰か一人が弁済すれば全員が免れる債務。',
  },
  {
    term: '保証',
    reading: 'ほしょう',
    category: '担保・債権',
    shortSummary: '主たる債務者が履行しない場合に、保証人が代わりに履行する責任を負う契約（書面または電磁的記録が必要）。',
  },

  // --- 会社・労働 ---
  {
    term: '法人',
    reading: 'ほうじん',
    category: '会社・労働',
    shortSummary: '自然人（生身の人間）以外で、法律により権利・義務の主体となる資格（法人格）を与えられた組織（株式会社など）。',
  },
  {
    term: '定款',
    reading: 'ていかん',
    category: '会社・労働',
    shortSummary: '法人の組織・活動に関する最も根本的な規則（会社の憲法）。設立時に発起人が作成し公証人の認証等を受ける。',
  },
  {
    term: '善管注意義務',
    reading: 'ぜんかんちゅういぎむ',
    category: '会社・労働',
    shortSummary: '「善良な管理者の注意義務」の略。その職業・地位にある人として社会通念上一般的に要求される高度な注意義務。',
  },
  {
    term: '忠実義務',
    reading: 'ちゅうじつぎむ',
    category: '会社・労働',
    shortSummary: '取締役等が法令・定款・株主総会決議を遵守し、会社のため忠実に職務を遂行すべき義務（会社法355条）。',
  },
  {
    term: '競業避止',
    reading: 'きょうぎょうひし',
    category: '会社・労働',
    shortSummary: '取締役や退職後の従業員などが、会社の事業と競合する取引や同業他社への転職・起業を控える義務。',
  },
  {
    term: '守秘義務',
    reading: 'しゅひぎむ',
    category: '会社・労働',
    shortSummary: '職務上知り得た秘密を正当な理由なく第三者に漏らしてはならない法的・契約上の義務。',
  },
  {
    term: '解雇',
    reading: 'かいこ',
    category: '会社・労働',
    shortSummary: '使用者側からの一方的な意思表示による労働契約の解約。客観的に合理的な理由と社会的相当性を欠く場合は無効（労契法16条）。',
  },
  {
    term: '懲戒',
    reading: 'ちょうかい',
    category: '会社・労働',
    shortSummary: '企業秩序違反に対して使用者が労働者に科す制裁（戒告・減給・出勤停止・懲戒解雇など）。就業規則の根拠と相当性が必要。',
  },
  {
    term: '労災',
    reading: 'ろうさい',
    category: '会社・労働',
    shortSummary: '労働災害（業務災害・通勤災害）。業務に起因する負傷・疾病・障害・死亡に対して労災保険給付等が行われる。',
  },
  {
    term: '割増賃金',
    reading: 'わりましちんぎん',
    category: '会社・労働',
    shortSummary: '時間外労働（25%以上／月60時間超50%以上）・休日労働（35%以上）・深夜労働（25%以上）に対して支払義務のある賃金。',
  },
  {
    term: '有給休暇',
    reading: 'ゆうきゅうきゅうか',
    category: '会社・労働',
    shortSummary: '一定期間継続勤務し8割以上出勤した労働者に付与される、賃金が支払われる休暇（年次有給休暇・労基法39条）。',
  },
  {
    term: '就業規則',
    reading: 'しゅうぎょうきそく',
    category: '会社・労働',
    shortSummary: '労働条件や職場規律を定めた会社の統一規則。常時10人以上の事業場では作成・労働基準監督署への届出義務がある。',
  },
  {
    term: '労働協約',
    reading: 'ろうどうきょうやく',
    category: '会社・労働',
    shortSummary: '労働組合と使用者との間で書面により締結された合意。就業規則や個別労働契約に優先する強い効力（規範的効力）を持つ。',
  },
  {
    term: '不当労働行為',
    reading: 'ふとうろうどうこうい',
    category: '会社・労働',
    shortSummary: '組合員への不利益取扱い・正当な理由のない団体交渉拒否・組合運営への支配介入など、労組法7条で禁止される使用者の行為。',
  },

  // --- 刑事・制裁 ---
  {
    term: '科料',
    reading: 'かりょう',
    category: '刑事・制裁',
    shortSummary: '1,000円以上1万円未満の金銭を納付させる「刑罰」（前科がつく刑事処分）。',
    everydayDiff: '同音の「過料」とは全く別！「科料」は刑罰（前科あり）、「過料」は行政上のペナルティ（前科なし）です。',
    contrastTerm: '過料',
  },
  {
    term: '過料',
    reading: 'かりょう',
    category: '刑事・制裁',
    shortSummary: '行政上の秩序違反に対して科される金銭的ペナルティ（秩序罰）。刑罰ではなく前科はつかない。',
    everydayDiff: '「あやまち料」と読み分けて区別されることも。刑罰である「科料」と混同しないよう注意！',
    contrastTerm: '科料',
  },
  {
    term: '執行猶予',
    reading: 'しっこうゆうよ',
    category: '刑事・制裁',
    shortSummary: '有罪判決で刑を言い渡しつつ、一定期間再犯なく過ごせば刑の言渡し自体の効力を失わせる制度。',
  },
  {
    term: '勾留',
    reading: 'こうりゅう',
    category: '刑事・制裁',
    shortSummary: '逮捕に引き続き、裁判官の勾留状に基づき被疑者・被告人の身体を原則10日間（最大20日間）拘束する処分。',
    everydayDiff: '刑罰の「拘留」（1日以上30日未満の自由刑）とは漢字も法的性質も異なります。',
    contrastTerm: '拘留',
  },
  {
    term: '没収',
    reading: 'ぼっしゅう',
    category: '刑事・制裁',
    shortSummary: '犯罪行為に供した物や犯罪によって得た物などの所有権を剥奪し国庫に帰属させる付加刑。',
  },
  {
    term: '不作為',
    reading: 'ふさくい',
    category: '刑事・制裁',
    shortSummary: '一定の行為をしないこと。法律上行うべき義務があるのに放置すると、不作為による違法や犯罪が成立する。',
    contrastTerm: '作為',
  },

  // --- 行政・手続 ---
  {
    term: '裁量',
    reading: 'さいりょう',
    category: '行政・手続',
    shortSummary: '法律が行政庁等に一定の判断余地（要件判断・効果選択）を委ねていること。逸脱・濫用があれば違法となる。',
  },
  {
    term: '許可',
    reading: 'きょか',
    category: '行政・手続',
    shortSummary: '法令で一般的に禁止されている行為を、特定の場合に解除して適法に行えるようにする行政処分（例: 営業許可）。',
    contrastTerm: '届出 / 認可',
  },
  {
    term: '認可',
    reading: 'にんか',
    category: '行政・手続',
    shortSummary: '当事者間の契約や決定などの法律行為を補充して、その法的効力を完成させる行政処分。',
    contrastTerm: '許可',
  },
  {
    term: '届出',
    reading: 'とどけで',
    category: '行政・手続',
    shortSummary: '一定の事項を行政庁に通知する行為。形式要件を満たし到達すれば原則として手続上の義務が完了する。',
    contrastTerm: '許可',
  },

  // --- 訴訟・紛争 ---
  {
    term: '抗弁',
    reading: 'こうべん',
    category: '訴訟・紛争',
    shortSummary: '相手方の請求原因事実を前提としつつ、その法的効果を障害・消滅・阻止する別個の事実を主張すること（例: 消滅時効の抗弁）。',
  },
  {
    term: '疎明',
    reading: 'そめい',
    category: '訴訟・紛争',
    shortSummary: '「一応確からしい」という程度に裁判官の心証を得させること。厳格な「証明」より緩やかで、仮処分等の迅速手続で用いられる。',
    contrastTerm: '証明',
  },
  {
    term: '既判力',
    reading: 'きはんりょく',
    category: '訴訟・紛争',
    shortSummary: '確定判決の判断内容に与えられる拘束力。以後、当事者も後訴の裁判所もこれに矛盾する主張・判断ができなくなる。',
  },
  {
    term: '差止請求',
    reading: 'さしとめせいきゅう',
    category: '訴訟・紛争',
    shortSummary: '違法な侵害行為やそのおそれがある場合に、損害賠償だけでなく侵害行為自体の停止・予防を求める請求。',
  },
  {
    term: '仮処分',
    reading: 'かりしょぶん',
    category: '訴訟・紛争',
    shortSummary: '本案訴訟の判決を待っていては回復不能な損害が生じる場合に、裁判所が暫定的な権利保護・現状維持を命じる保全処分。',
  },
  {
    term: '保全',
    reading: 'ほぜん',
    category: '訴訟・紛争',
    shortSummary: '将来の強制執行や権利実現を確保するため、訴訟に先立って財産を仮差押えしたり仮の地位を定めたりする手続。',
  },
  {
    term: '控訴',
    reading: 'こうそ',
    category: '訴訟・紛争',
    shortSummary: '第一審（地裁・簡裁等）の未確定判決に不服がある場合に、直近の上級裁判所（高裁等）へ再審理を求める不服申立て。',
    contrastTerm: '上告',
  },
  {
    term: '上告',
    reading: 'じょうこく',
    category: '訴訟・紛争',
    shortSummary: '第二審（控訴審）判決に対し、憲法違反や法令解釈の誤りなどを理由に最高裁判所等へ不服を申し立てること。',
    contrastTerm: '控訴',
  },
  {
    term: '再審',
    reading: 'さいしん',
    category: '訴訟・紛争',
    shortSummary: 'すでに確定した判決に重大な瑕疵（偽証や新証拠など）がある場合に、例外的に審理をやり直す非常救済手続。',
  },
  {
    term: '和解',
    reading: 'わかい',
    category: '訴訟・紛争',
    shortSummary: '紛争当事者が互いに譲歩して争いを終了させる合意。訴訟上の和解調書は確定判決と同一の効力を持つ。',
  },
  {
    term: '調停',
    reading: 'ちょうてい',
    category: '訴訟・紛争',
    shortSummary: '裁判所の調停委員会が当事者の間に入り、話合いによる円満な合意解決をあっせんする手続。',
    contrastTerm: '仲裁',
  },
  {
    term: '仲裁',
    reading: 'ちゅうさい',
    category: '訴訟・紛争',
    shortSummary: '当事者の合意により裁判所以外の第三者（仲裁人）の判断に紛争解決を委ね、その仲裁判断に従うADR手続。',
    contrastTerm: '調停',
  },
  {
    term: '立証責任',
    reading: 'りっしょうせきにん',
    category: '訴訟・紛争',
    shortSummary: '裁判で重要な事実の存否が最後まで不明（真偽不明）だった場合に、不利益な判断を受けることになる一方当事者の負担。',
  },
  {
    term: '管轄',
    reading: 'かんかつ',
    category: '訴訟・紛争',
    shortSummary: 'どの裁判所や行政機関がその事件・事務を取り扱う権限を持つかという事務分配の定め。',
  },
  {
    term: '強制執行',
    reading: 'きょうせいしっこう',
    category: '訴訟・紛争',
    shortSummary: '債務者が判決や公正証書どおりに履行しない場合に、国家権力（裁判所・執行官）によって強制的に債権を実現する手続。',
  },
  {
    term: '破産',
    reading: 'はさん',
    category: '訴訟・紛争',
    shortSummary: '支払不能・債務超過に陥った債務者の全財産を換価し、全債権者へ公平に配当する清算型倒産手続。',
  },
  {
    term: '免責',
    reading: 'めんせき',
    category: '訴訟・紛争',
    shortSummary: '法的責任や債務の支払義務を免除されること（破産手続における免責許可決定や契約上の免責条項）。',
  },
  {
    term: '禁錮',
    reading: 'きんこ',
    category: '刑事・制裁',
    shortSummary: '刑事施設に拘置するが懲役のような労役（作業）が科されない自由刑（改正刑法で「拘禁刑」へ一本化）。',
  },
  {
    term: '罰金',
    reading: 'ばっきん',
    category: '刑事・制裁',
    shortSummary: '原則1万円以上の金銭を納付させる刑罰。科料より重く、前科がつく。',
    contrastTerm: '科料 / 過料',
  },
  {
    term: '両罰規定',
    reading: 'りょうばつきてい',
    category: '刑事・制裁',
    shortSummary: '法人の従業員が業務に関して違法行為をした場合、実行者本人だけでなく法人にも罰金刑を科す規定。',
  },
  {
    term: '親告罪',
    reading: 'しんこくざい',
    category: '刑事・制裁',
    shortSummary: '被害者等の告訴がなければ検察官が公訴提起（起訴）できない犯罪（例: 名誉毀損罪）。',
  },
  {
    term: '正当防衛',
    reading: 'せいとうぼうえい',
    category: '刑事・制裁',
    shortSummary: '急迫不正の侵害に対し、自己または他人の権利を防衛するためやむを得ずにした行為。違法性が阻却され無罪・免責となる。',
  },
  {
    term: '緊急避難',
    reading: 'きんきゅうひなん',
    category: '刑事・制裁',
    shortSummary: '現在の危難を避けるためやむを得ずにした行為で、生じた害が避けようとした害の程度を超えないもの。',
  },
  {
    term: '違法性阻却',
    reading: 'いほうせいそきゃく',
    category: '刑事・制裁',
    shortSummary: '形式的には禁止行為に該当しても、正当行為・正当防衛などの特別事由により法全体の見地から違法でなくなること。',
  },
  {
    term: '構成要件',
    reading: 'こうせいようけん',
    category: '刑事・制裁',
    shortSummary: '法律が刑罰の対象として類型化した行為の条件（主体・客体・行為・結果など）。',
  },
  {
    term: '未遂',
    reading: 'みすい',
    category: '刑事・制裁',
    shortSummary: '犯罪の実行に着手したが、結果を発生させずに遂げなかったこと。法律に特別規定がある場合に限り処罰される。',
  },
  {
    term: '共犯',
    reading: 'きょうはん',
    category: '刑事・制裁',
    shortSummary: '2人以上が関与して犯罪を実現する形態（共同正犯・教唆犯・幇助犯）。',
  },
  {
    term: '聴聞',
    reading: 'ちょうもん',
    category: '行政・手続',
    shortSummary: '許認可の取消しなど重大な不利益処分を行う前に、行政庁が当事者に口頭で意見陳述・反論の機会を与える手続。',
  },
  {
    term: '弁明',
    reading: 'べんめい',
    category: '行政・手続',
    shortSummary: '不利益処分に先立ち、原則として書面により当事者に言い分を述べる機会を与える行政手続。',
  },
  {
    term: '行政指導',
    reading: 'ぎょうせいしどう',
    category: '行政・手続',
    shortSummary: '行政機関が一定の行政目的を実現するため、法的強制力なしに指導・勧告・助言により任意の協力を求める行為。',
  },
  {
    term: '勧告',
    reading: 'かんこく',
    category: '行政・手続',
    shortSummary: '行政機関等が是正や一定の措置をとるよう公式に促す行為。それ自体に強制力はないが、従わないと公表や命令に繋がることが多い。',
  },
  {
    term: '委任',
    reading: 'いにん',
    category: '民法・契約',
    shortSummary: '法律行為や事務の処理を相手方に委託し、相手方が承諾する契約。受任者は原則として善管注意義務を負う。',
    contrastTerm: '請負',
  },
  {
    term: '請負',
    reading: 'うけおい',
    category: '民法・契約',
    shortSummary: 'ある仕事の「完成」を約束し、その結果に対して報酬を支払う契約（システム開発・建設など）。',
    contrastTerm: '委任',
  },
  {
    term: '賃貸借',
    reading: 'ちんたいしゃく',
    category: '民法・契約',
    shortSummary: '相手方に目的物を使用収益させ、これに対して賃料を支払うことを約する継続的契約。',
  },
  {
    term: '寄託',
    reading: 'きたく',
    category: '民法・契約',
    shortSummary: 'ある物を保管することを相手方に委託し、相手方がこれを承諾して受け取る契約（倉庫業・クローク等）。',
  },
  {
    term: '相隣関係',
    reading: 'そうりんかんけい',
    category: '民法・契約',
    shortSummary: '隣接する不動産の所有者・利用者同士の利用を調整するための民法上のルール（通行権・竹木切除等）。',
  },
  {
    term: '共有',
    reading: 'きょうゆう',
    category: '民法・契約',
    shortSummary: '1つの物を複数の人が持分（割合）に応じて共同で所有する状態。変更行為には全員の同意が必要。',
  },
  {
    term: '占有',
    reading: 'せんゆう',
    category: '民法・契約',
    shortSummary: '自己のためにする意思をもって物を事実上支配している状態。所有権の有無とは別個に法的保護を受ける。',
  },
  {
    term: '即時取得',
    reading: 'そくじしゅとく',
    category: '民法・契約',
    shortSummary: '取引行為によって平穏・公然・善意・無過失で動産の占有を始めた者が、元の売主に権利がなくても所有権を取得する制度。',
  },
  {
    term: '不当利得',
    reading: 'ふとうりとく',
    category: '民法・契約',
    shortSummary: '法律上の原因なく他人の財産・労務によって利益を受け、その他人に損失を及ぼした場合の返還義務。',
  },
  {
    term: '事務管理',
    reading: 'じむかんり',
    category: '民法・契約',
    shortSummary: '義務がないのに他人のために事務（修繕や救助等）を管理すること。本人の利益に適合する方法で行う義務がある。',
  },
  {
    term: '契約不適合',
    reading: 'けいやくふてきごう',
    category: '民法・契約',
    shortSummary: '引き渡された目的物が種類・品質・数量に関して契約内容に適合しない状態。追完・代金減額・解除・賠償の根拠となる。',
    contrastTerm: '瑕疵',
  },
  {
    term: '同時履行',
    reading: 'どうじりこう',
    category: '民法・契約',
    shortSummary: '双務契約で、相手方が債務の履行を提供するまで自分の債務の履行を拒める権利（同時履行の抗弁権）。',
  },
  {
    term: '危険負担',
    reading: 'きけんふたん',
    category: '民法・契約',
    shortSummary: '当事者双方に責任のない事由（天災等）で目的物が滅失したとき、買主が代金支払義務を拒めるかという問題。',
  },
  {
    term: '債権譲渡',
    reading: 'さいけんじょうと',
    category: '担保・債権',
    shortSummary: '債権の内容を変えずに他人に移転する契約。債務者対抗要件は通知または承諾。',
  },
  {
    term: '債務引受',
    reading: 'さいむひきうけ',
    category: '担保・債権',
    shortSummary: '他人の債務を引き受ける契約。元の債務者も残る「併存的」と、元の債務者が免れる「免責的」がある。',
  },
  {
    term: '法定利率',
    reading: 'ほうていりりつ',
    category: '担保・債権',
    shortSummary: '当事者間で利率の合意がない場合に法律上自動適用される利率（民法改正により変動制・当初年3%）。',
  },
  {
    term: '個人情報',
    reading: 'こじんじょうほう',
    category: '行政・手続',
    shortSummary: '生存する個人に関する情報で、氏名・生年月日等により特定の個人を識別できるもの、または個人識別符号を含むもの。',
  },
  {
    term: '匿名加工情報',
    reading: 'とくめいかこうじょうほう',
    category: '行政・手続',
    shortSummary: '特定の個人を識別できず、元の個人情報を復元できないように加工した個人に関する情報。',
  },
  {
    term: '労働者',
    reading: 'ろうどうしゃ',
    category: '会社・労働',
    shortSummary: '職業の種類を問わず、事業または事務所に使用され賃金を支払われる者（労基法9条）。実態（使用従属性）で判断される。',
  },
  {
    term: '使用者',
    reading: 'しようしゃ',
    category: '会社・労働',
    shortSummary: '事業主、事業の経営担当者、その他労働者に関する事項について事業主のために行為をするすべての者（労基法10条）。',
  },
  {
    term: '平均賃金',
    reading: 'へいきんちんぎん',
    category: '会社・労働',
    shortSummary: '解雇予告手当や休業手当の算定基準となる1日当たりの賃金額。原則として直前3か月間の賃金総額をその期間の総日数で除す。',
  },
  {
    term: '解雇予告',
    reading: 'かいこよこく',
    category: '会社・労働',
    shortSummary: '使用者が労働者を解雇する際、少なくとも30日前に予告するか、30日分以上の平均賃金（解雇予告手当）を支払う義務。',
  },
  {
    term: '労使協定',
    reading: 'ろうしきょうてい',
    category: '会社・労働',
    shortSummary: '使用者と労働者の過半数代表（または過半数組合）との書面協定。36協定など労基法の罰則を解除する免罰効果を持つ。',
  },
  {
    term: '法定労働時間',
    reading: 'ほうていろうどうじかん',
    category: '会社・労働',
    shortSummary: '労働基準法が定める労働時間の上限。原則として1日8時間・1週40時間。これを超えるには36協定が必要。',
  },
  {
    term: '公訴時効',
    reading: 'こうそじこう',
    category: '刑事・制裁',
    shortSummary: '犯罪行為が終わった時から一定期間が経過すると検察官が起訴できなくなる制度。',
  },
  {
    term: '法定刑',
    reading: 'ほうていけい',
    category: '刑事・制裁',
    shortSummary: '個々の犯罪について法律の条文上に規定されている刑罰の種類と幅。',
  },
  {
    term: '特別決議',
    reading: 'とくべつけつぎ',
    category: '会社・労働',
    shortSummary: '定款変更・合併・事業譲渡など重要事項で必要な株主総会の厳格な決議要件（原則、過半数出席かつ3分の2以上の賛成）。',
  },
  {
    term: '利益相反',
    reading: 'りえきそうはん',
    category: '会社・労働',
    shortSummary: '一方の利益を図ることが他方の不利益となる関係。取締役と会社の取引などでは取締役会等の承認が必要。',
  },
  {
    term: '開示請求',
    reading: 'かいじせいきゅう',
    category: '行政・手続',
    shortSummary: '行政文書や保有個人データ、または権利侵害の発信者情報などの開示を法律に基づき求める権利。',
  },
  {
    term: '不服申立て',
    reading: 'ふふくもうしたて',
    category: '行政・手続',
    shortSummary: '違法または不当な行政処分に対して、審査請求など行政内部での見直しを求める救済手続。',
  },
  {
    term: '国家賠償',
    reading: 'こっかばいしょう',
    category: '行政・手続',
    shortSummary: '公務員の違法な公権力行使や道路・河川など公の営造物の瑕疵によって生じた損害を国・自治体が賠償する責任。',
  },
  {
    term: '違憲',
    reading: 'いけん',
    category: '行政・手続',
    shortSummary: '法律・命令・処分などが国の最高法規である日本国憲法に違反していること。違憲の法令は効力を有しない。',
  },
  {
    term: '経過措置',
    reading: 'けいかそち',
    category: '法制執務',
    shortSummary: '法令の新設・改正・廃止に伴い、旧ルールから新ルールへの移行期に生じる混乱や不利益を調整するために附則で定める特例。',
  },
  {
    term: '別表',
    reading: 'べっぴょう',
    category: '法制執務',
    shortSummary: '条文中に書き込むと煩雑になる基準値・対象品目・算出表などを法令末尾に一覧表として切り出したもの。条文と同等の法的効力を持つ。',
  },
];

export const LEGAL_TERM_MAP: ReadonlyMap<string, LegalTermEntry> = new Map(
  LEGAL_TERM_EXPLANATIONS.map((entry) => [entry.term, entry])
);

// --- 70+ Legislative Omitted-Okurigana Completion Map (法令送り仮名補完マップ) ---
// Legislative Japanese omits okurigana in compound nouns (e.g., 雇入れ, 申込み, 引渡し, 支払).
// Each entry expands to segments with subtle `[kana]` modern hints.
export const OKURIGANA_MAP: Readonly<Record<string, readonly OkuriganaSegment[]>> = {
  雇入れ: [{ text: '雇' }, { text: 'い', hint: true }, { text: '入れ' }],
  申込み: [{ text: '申' }, { text: 'し', hint: true }, { text: '込み' }],
  申込: [{ text: '申' }, { text: 'し', hint: true }, { text: '込' }, { text: 'み', hint: true }],
  引渡し: [{ text: '引' }, { text: 'き', hint: true }, { text: '渡し' }],
  引渡: [{ text: '引' }, { text: 'き', hint: true }, { text: '渡' }, { text: 'し', hint: true }],
  取扱い: [{ text: '取' }, { text: 'り', hint: true }, { text: '扱い' }],
  取扱: [{ text: '取' }, { text: 'り', hint: true }, { text: '扱' }, { text: 'い', hint: true }],
  差押え: [{ text: '差' }, { text: 'し', hint: true }, { text: '押え' }],
  差押: [{ text: '差' }, { text: 'し', hint: true }, { text: '押' }, { text: 'さえ', hint: true }],
  取消し: [{ text: '取' }, { text: 'り', hint: true }, { text: '消し' }],
  取消: [{ text: '取' }, { text: 'り', hint: true }, { text: '消' }, { text: 'し', hint: true }],
  届出: [{ text: '届' }, { text: 'け', hint: true }, { text: '出' }],
  支払: [{ text: '支払' }, { text: 'い', hint: true }],
  申立て: [{ text: '申' }, { text: 'し', hint: true }, { text: '立て' }],
  申立: [{ text: '申' }, { text: 'し', hint: true }, { text: '立' }, { text: 'て', hint: true }],
  売渡し: [{ text: '売' }, { text: 'り', hint: true }, { text: '渡し' }],
  買戻し: [{ text: '買' }, { text: 'い', hint: true }, { text: '戻し' }],
  立入り: [{ text: '立' }, { text: 'ち', hint: true }, { text: '入り' }],
  組合せ: [{ text: '組' }, { text: 'み', hint: true }, { text: '合せ' }],
  呼出し: [{ text: '呼' }, { text: 'び', hint: true }, { text: '出し' }],
  切替え: [{ text: '切' }, { text: 'り', hint: true }, { text: '替え' }],
  繰越し: [{ text: '繰' }, { text: 'り', hint: true }, { text: '越し' }],
  繰入れ: [{ text: '繰' }, { text: 'り', hint: true }, { text: '入れ' }],
  割増し: [{ text: '割' }, { text: 'り', hint: true }, { text: '増し' }],
  読替え: [{ text: '読' }, { text: 'み', hint: true }, { text: '替え' }],
  書換え: [{ text: '書' }, { text: 'き', hint: true }, { text: '換え' }],
  打切り: [{ text: '打' }, { text: 'ち', hint: true }, { text: '切り' }],
  見直し: [{ text: '見' }, { text: 'な', hint: true }, { text: 'おし' }],
  受渡し: [{ text: '受' }, { text: 'け', hint: true }, { text: '渡し' }],
  預入れ: [{ text: '預' }, { text: 'け', hint: true }, { text: '入れ' }],
  払戻し: [{ text: '払' }, { text: 'い', hint: true }, { text: '戻し' }],
  据置き: [{ text: '据' }, { text: 'え', hint: true }, { text: '置き' }],
  割当て: [{ text: '割' }, { text: 'り', hint: true }, { text: '当て' }],
  積立て: [{ text: '積' }, { text: 'み', hint: true }, { text: '立て' }],
  振替え: [{ text: '振' }, { text: 'り', hint: true }, { text: '替え' }],
  引受け: [{ text: '引' }, { text: 'き', hint: true }, { text: '受け' }],
  引受: [{ text: '引' }, { text: 'き', hint: true }, { text: '受' }, { text: 'け', hint: true }],
  締切り: [{ text: '締' }, { text: 'め', hint: true }, { text: '切り' }],
  貼付け: [{ text: '貼' }, { text: 'り', hint: true }, { text: '付け' }],
  組入れ: [{ text: '組' }, { text: 'み', hint: true }, { text: '入れ' }],
  差引き: [{ text: '差' }, { text: 'し', hint: true }, { text: '引き' }],
  取下げ: [{ text: '取' }, { text: 'り', hint: true }, { text: '下げ' }],
  申出: [{ text: '申' }, { text: 'し', hint: true }, { text: '出' }],
  打合せ: [{ text: '打' }, { text: 'ち', hint: true }, { text: '合せ' }],
  手続: [{ text: '手続' }, { text: 'き', hint: true }],
  受付: [{ text: '受' }, { text: 'け', hint: true }, { text: '付' }, { text: 'け', hint: true }],
  見積り: [{ text: '見' }, { text: 'つ', hint: true }, { text: '積り' }],
  割合: [{ text: '割' }, { text: 'り', hint: true }, { text: '合' }, { text: 'い', hint: true }],
  場合分け: [{ text: '場合分' }, { text: 'け', hint: true }],
  買入れ: [{ text: '買' }, { text: 'い', hint: true }, { text: '入れ' }],
  売払い: [{ text: '売' }, { text: 'り', hint: true }, { text: '払い' }],
  貸付け: [{ text: '貸' }, { text: 'し', hint: true }, { text: '付け' }],
  借入れ: [{ text: '借' }, { text: 'り', hint: true }, { text: '入れ' }],
  受入れ: [{ text: '受' }, { text: 'け', hint: true }, { text: '入れ' }],
  差止め: [{ text: '差' }, { text: 'し', hint: true }, { text: '止め' }],
  差止: [{ text: '差' }, { text: 'し', hint: true }, { text: '止' }, { text: 'め', hint: true }],
  取戻し: [{ text: '取' }, { text: 'り', hint: true }, { text: '戻し' }],
  取調べ: [{ text: '取' }, { text: 'り', hint: true }, { text: '調べ' }],
  取決め: [{ text: '取' }, { text: 'り', hint: true }, { text: '決め' }],
  取締り: [{ text: '取' }, { text: 'り', hint: true }, { text: '締り' }],
  積戻し: [{ text: '積' }, { text: 'み', hint: true }, { text: '戻し' }],
  持込み: [{ text: '持' }, { text: 'ち', hint: true }, { text: '込み' }],
  持出し: [{ text: '持' }, { text: 'ち', hint: true }, { text: '出し' }],
  払込み: [{ text: '払' }, { text: 'い', hint: true }, { text: '込み' }],
  振込み: [{ text: '振' }, { text: 'り', hint: true }, { text: '込み' }],
  振出し: [{ text: '振' }, { text: 'り', hint: true }, { text: '出し' }],
  裏書: [{ text: '裏書' }, { text: 'き', hint: true }],
  但書: [{ text: '但書' }, { text: 'き', hint: true }],
  覚書: [{ text: '覚書' }, { text: 'き', hint: true }],
  立会い: [{ text: '立' }, { text: 'ち', hint: true }, { text: '会い' }],
  付添い: [{ text: '付' }, { text: 'き', hint: true }, { text: '添い' }],
  申入れ: [{ text: '申' }, { text: 'し', hint: true }, { text: '入れ' }],
  申合せ: [{ text: '申' }, { text: 'し', hint: true }, { text: '合せ' }],
  話合い: [{ text: '話' }, { text: 'し', hint: true }, { text: '合い' }],
  買受け: [{ text: '買' }, { text: 'い', hint: true }, { text: '受け' }],
  請負い: [{ text: '請' }, { text: 'け', hint: true }, { text: '負い' }],
};

// --- 115+ Difficult Legal Kanji Furigana / Ruby Map (難読法律漢字ふりがなマップ) ---
export const LEGAL_RUBY_MAP: Readonly<Record<string, string>> = {
  瑕疵: 'かし',
  相殺: 'そうさい',
  催告: 'さいこく',
  遡及: 'そきゅう',
  羈束: 'きそく',
  齟齬: 'そご',
  懈怠: 'けたい',
  宥恕: 'ゆうじょ',
  毀損: 'きそん',
  斡旋: 'あっせん',
  勾留: 'こうりゅう',
  科料: 'かりょう',
  過料: 'かりょう',
  没収: 'ぼっしゅう',
  弁済: 'べんさい',
  供託: 'きょうたく',
  求償: 'きゅうしょう',
  詐害: 'さがい',
  除斥: 'じょせき',
  疎明: 'そめい',
  既判力: 'きはんりょく',
  附則: 'ふそく',
  施行: 'しこう',
  公布: 'こうふ',
  準用: 'じゅんよう',
  心裡留保: 'しんりりゅうほ',
  表見代理: 'ひょうけんだいり',
  先取特権: 'さきどりとっけん',
  留置権: 'りゅうちけん',
  抵当権: 'ていとうけん',
  質権: 'しちけん',
  強迫: 'きょうはく',
  錯誤: 'さくご',
  追認: 'ついにん',
  抗弁: 'こうべん',
  禁錮: 'きんこ',
  聴聞: 'ちょうもん',
  弁明: 'べんめい',
  競業避止: 'きょうぎょうひし',
  善管注意義務: 'ぜんかんちゅういぎむ',
  遺留分: 'いりゅうぶん',
  親権: 'しんけん',
  後見: 'こうけん',
  保佐: 'ほさ',
  補助: 'ほじょ',
  寄託: 'きたく',
  請負: 'うけおい',
  委任: 'いにん',
  相隣: 'そうりん',
  地役権: 'ちえきけん',
  地上権: 'ちじょうけん',
  永小作権: 'えいこさくけん',
  入会権: 'いりあいけん',
  占有: 'せんゆう',
  代位: 'だいい',
  混同: 'こんどう',
  更改: 'こうかい',
  免除: 'めんじょ',
  連帯: 'れんたい',
  保証: 'ほしょう',
  定款: 'ていかん',
  発起人: 'ほっきにん',
  稟議: 'りんぎ',
  懲戒: 'ちょうかい',
  解雇: 'かいこ',
  賃金: 'ちんぎん',
  労災: 'ろうさい',
  協約: 'きょうやく',
  斡旋案: 'あっせんあん',
  調停: 'ちょうてい',
  仲裁: 'ちゅうさい',
  和解: 'わかい',
  控訴: 'こうそ',
  上告: 'じょうこく',
  抗告: 'こうこく',
  再審: 'さいしん',
  忌避: 'きひ',
  除斥事由: 'じょせきじゆう',
  回避: 'かいひ',
  送達: 'そうたつ',
  公示送達: 'こうじそうたつ',
  仮差押え: 'かりさしおさえ',
  仮処分: 'かりしょぶん',
  保全: 'ほぜん',
  競売: 'けいばい',
  配当: 'はいとう',
  破産: 'はさん',
  免責: 'めんせき',
  更生: 'こうせい',
  再生: 'さいせい',
  教唆: 'きょうさ',
  幇助: 'ほうじょ',
  正犯: 'せいはん',
  未遂: 'みすい',
  既遂: 'きすい',
  中止犯: 'ちゅうしはん',
  阻却: 'そきゃく',
  酌量: 'しゃくりょう',
  情状: 'じょうじょう',
  執行猶予: 'しっこうゆうよ',
  仮釈放: 'かりしゃくほう',
  起訴猶予: 'きそゆうよ',
  公訴: 'こうそ',
  親告罪: 'しんこくざい',
  告訴: 'こくそ',
  告発: 'こくはつ',
  自首: 'じしゅ',
  証憑: 'しょうひょう',
  隠滅: 'いんめつ',
  偽証: 'ぎしょう',
  誣告: 'ぶこく',
  賄賂: 'わいろ',
  収賄: 'しゅうわい',
  贈賄: 'ぞうわい',
  横領: 'おうりょう',
  背任: 'はいにん',
  恐喝: 'きょうかつ',
  強要: 'きょうよう',
  遺棄: 'いき',
  略取: 'りゃくしゅ',
  誘拐: 'ゆうかい',
  猥褻: 'わいせつ',
  頒布: 'はんぷ',
  陳列: 'ちんれつ',
  公然: 'こうぜん',
  侮辱: 'ぶじょく',
  毀棄: 'きき',
  隠匿: 'いんとく',
  不作為: 'ふさくい',
  裁量: 'さいりょう',
  羈束行為: 'きそくこうい',
  瑕疵ある: 'かしある',
  公定力: 'こうていりょく',
  不可争力: 'ふかそうりょく',
  代執行: 'だいしっこう',
  執行罰: 'しっこうばつ',
  直接強制: 'ちょくせつきょうせい',
  即時強制: 'そくじきょうせい',
  訓示規定: 'くんじきてい',
  強行規定: 'きょうこうきてい',
  任意規定: 'にんいきてい',
  効力規定: 'こうりょくきてい',
  取締規定: 'とりしまりきてい',
  経過措置: 'けいかそち',
  別表: 'べっぴょう',
  電磁的記録: 'でんじてききろく',
  主務大臣: 'しゅむだいじん',
  若しくは: 'もしくは',
  並びに: 'ならびに',
  直ちに: 'ただちに',
  速やかに: 'すみやかに',
  遅滞なく: 'ちたいなく',
  慰謝料: 'いしゃりょう',
  填補: 'てんぽ',
  補填: 'ほてん',
  帰責: 'きせき',
  過怠: 'かたい',
  延滞: 'えんたい',
  滞納: 'たいのう',
  徴収: 'ちょうしゅう',
  賦課: 'ふか',
  減免: 'げんめん',
  還付: 'かんぷ',
  充当: 'じゅうとう',
  控除: 'こうじょ',
  算入: 'さんにゅう',
  参酌: 'さんしゃく',
  斟酌: 'しんしゃく',
  勘案: 'かんあん',
  遵守: 'じゅんしゅ',
  励行: 'れいこう',
  是正: 'ぜせい',
  勧告: 'かんこく',
  戒告: 'かいこく',
  譴責: 'けんせき',
  減給: 'げんきゅう',
  諭旨: 'ゆし',
  免職: 'めんしょく',
  罷免: 'ひめん',
  弾劾: 'だんがい',
  諮問: 'しもん',
  答申: 'とうしん',
  建議: 'けんぎ',
  具申: 'ぐしん',
  上申: 'じょうしん',
  稟請: 'りんせい',
  認可: 'にんか',
  免許: 'めんきょ',
  特許: 'とっきょ',
  剥奪: 'はくだつ',
  喪失: 'そうしつ',
  消滅: 'しょうめつ',
  存続: 'そんぞく',
  承継: 'しょうけい',
  包括承継: 'ほうかつしょうけい',
  特定承継: 'とくていしょうけい',
  譲渡: 'じょうと',
  譲受: 'ゆずりうけ',
  贈与: 'ぞうよ',
  遺贈: 'いぞう',
  死因贈与: 'しいんぞうよ',
  相続: 'そうぞく',
  代襲: 'だいしゅう',
  廃除: 'はいじょ',
  欠格: 'けっかく',
  放棄: 'ほうき',
  限定承認: 'げんていしょうにん',
  単純承認: 'たんじゅんしょうにん',
};

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function buildAlternationRegex(keys: string[]): RegExp {
  const sorted = [...keys].sort((a, b) => b.length - a.length);
  return new RegExp(sorted.map(escapeRegExp).join('|'), 'g');
}

const LEGAL_TERM_REGEX = buildAlternationRegex(LEGAL_TERM_EXPLANATIONS.map((e) => e.term));
const OKURIGANA_REGEX = buildAlternationRegex(Object.keys(OKURIGANA_MAP));
const RUBY_REGEX = buildAlternationRegex(Object.keys(LEGAL_RUBY_MAP));

export type EnrichedTextToken =
  | { kind: 'plain'; text: string }
  | { kind: 'okurigana'; raw: string; segments: readonly OkuriganaSegment[] }
  | { kind: 'ruby'; text: string; reading: string };

/**
 * Splits a plain text fragment into okurigana completion & ruby tokens
 * without touching HTML strings or using dangerouslySetInnerHTML.
 */
export function tokenizeDisplayEnhancements(
  text: string,
  enableOkurigana: boolean,
  enableRuby: boolean
): EnrichedTextToken[] {
  if (!text || (!enableOkurigana && !enableRuby)) {
    return [{ kind: 'plain', text }];
  }

  // First pass: okurigana
  let intermediate: EnrichedTextToken[];
  if (enableOkurigana) {
    intermediate = [];
    OKURIGANA_REGEX.lastIndex = 0;
    let cursor = 0;
    let m: RegExpExecArray | null;
    while ((m = OKURIGANA_REGEX.exec(text)) !== null) {
      if (m.index > cursor) {
        intermediate.push({ kind: 'plain', text: text.slice(cursor, m.index) });
      }
      const matched = m[0];
      const segments = OKURIGANA_MAP[matched];
      if (segments) {
        intermediate.push({ kind: 'okurigana', raw: matched, segments });
      } else {
        intermediate.push({ kind: 'plain', text: matched });
      }
      cursor = m.index + matched.length;
    }
    if (cursor < text.length) {
      intermediate.push({ kind: 'plain', text: text.slice(cursor) });
    }
  } else {
    intermediate = [{ kind: 'plain', text }];
  }

  if (!enableRuby) return intermediate;

  // Second pass: ruby on remaining plain segments
  const out: EnrichedTextToken[] = [];
  for (const tok of intermediate) {
    if (tok.kind !== 'plain') {
      out.push(tok);
      continue;
    }
    RUBY_REGEX.lastIndex = 0;
    let cursor = 0;
    let m: RegExpExecArray | null;
    while ((m = RUBY_REGEX.exec(tok.text)) !== null) {
      if (m.index > cursor) {
        out.push({ kind: 'plain', text: tok.text.slice(cursor, m.index) });
      }
      const matched = m[0];
      const reading = LEGAL_RUBY_MAP[matched];
      if (reading) {
        out.push({ kind: 'ruby', text: matched, reading });
      } else {
        out.push({ kind: 'plain', text: matched });
      }
      cursor = m.index + matched.length;
    }
    if (cursor < tok.text.length) {
      out.push({ kind: 'plain', text: tok.text.slice(cursor) });
    }
  }
  return out;
}

export type LegalTermSegment =
  | { kind: 'plain'; text: string }
  | { kind: 'legal_term'; text: string; entry: LegalTermEntry };

/**
 * Splits a plain text leaf (strictly outside statutory RefSpan & DefSpan!)
 * into plain fragments and legal term explanation spans.
 */
export function splitLegalTermSegments(
  text: string,
  enabled: boolean
): LegalTermSegment[] {
  if (!enabled || !text) {
    return [{ kind: 'plain', text }];
  }
  const out: LegalTermSegment[] = [];
  LEGAL_TERM_REGEX.lastIndex = 0;
  let cursor = 0;
  let m: RegExpExecArray | null;
  while ((m = LEGAL_TERM_REGEX.exec(text)) !== null) {
    const matched = m[0];
    // Prevent false positives for ultra-common words embedded inside unrelated kanji compounds
    // e.g. 'とき' inside 'ひととき' or '場合' when preceded/followed safely; allow standard Japanese grammar!
    if (matched === 'とき') {
      const prevChar = m.index > 0 ? text[m.index - 1] : '';
      // Only trigger legislative conditional 'とき' after verb/adjective endings or particles (る・た・い・ない・ある・ず)
      if (!prevChar || !/[るたいずぬきぎしじちびみりえけせてねへめれおこそとのほもろ]/.test(prevChar)) {
        continue;
      }
    }
    const entry = LEGAL_TERM_MAP.get(matched);
    if (!entry) continue;
    if (m.index > cursor) {
      out.push({ kind: 'plain', text: text.slice(cursor, m.index) });
    }
    out.push({ kind: 'legal_term', text: matched, entry });
    cursor = m.index + matched.length;
  }
  if (cursor < text.length) {
    out.push({ kind: 'plain', text: text.slice(cursor) });
  }
  return out.length > 0 ? out : [{ kind: 'plain', text }];
}
