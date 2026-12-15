//! "Hoe werkt het?": vragen en antwoorden.
use super::theme::*;
use egui::{vec2, Align, Color32, Context, Layout, Sense, Stroke};

const FAQ: &[(&str, &[&str])] = &[
    ("Wat doet deze app precies?", &[
        "Hij doet exact wat jij op blokmap.com zou doen: op het moment dat de reservaties openen, vraagt hij namens jou de gekozen blokken aan. Hij is alleen sneller en vergeet het niet.",
        "Concreet: 90 seconden vooraf ververst hij je login en zet hij zijn klok gelijk met die van Blokmap. Op de seconde dat de wachtzaal opent, stuurt hij je aanvraag (dezelfde aanvraag als de knop \"Reserveren\" op de site). Daarna volgt hij je reservatie op tot je weet of het gelukt is.",
    ]),
    ("Hoe plan ik een reservatie?", &[
        "In drie stappen, bovenaan zie je waar je bent. **1. Waar en wanneer**: kies de locatie, een of meer dagen en je blokken. **2. Extra's** (mag je overslaan): vrienden die mee reserveren en een voorkeur voor zones. Heeft je locatie geen zones en heb je geen vrienden op Blokmap, dan valt deze stap weg. **3. Starten**: kijk alles na, kies hoe de app start en test of alles klaar staat.",
        "Met **Terug** of door op een afgewerkte stap bovenaan te klikken, ga je terug. Je keuzes blijven bewaard. Een kleine **i** naast een titel geeft uitleg als je erover beweegt.",
    ]),
    ("Volzet: kan de app melden als er een plaats vrijkomt?", &[
        "Ja. Open bovenaan **Vrije plaatsen**, kies de locatie, de dagen en de blokken die je wil, en van wanneer tot wanneer de app moet kijken. Zodra er op een van die blokken een plaats vrij is, krijg je een **Windows-melding**; klik erop en de app komt naar voren. Reserveren doe je dan zelf op blokmap.com. Blokken waarvoor je al een reservatie hebt, slaat de app over.",
        "Zet je **Meteen reserveren** aan, dan neemt de app de plaats zelf zodra ze vrijkomt (met je zonevoorkeur, als je die hebt) en meldt hij of het gelukt is. Doe dat alleen voor blokken waarop je zeker komt: kom je niet, dan zet Blokmap je (in een zone met check-in) op **afwezig**. Staat het uit, dan kijkt de app alleen: hij stuurt nooit een aanvraag om te testen of er plaats is.",
        "De app moet **open blijven** zolang hij kijkt (minimaliseren mag) en je pc moet aan staan. Begint je kijkvenster pas later, dan start Windows de app op dat moment zelf.",
    ]),
    ("Wanneer komen er plaatsen vrij?", &[
        "Vooral wanneer reservaties **vervallen** van wie niet incheckt. Dat gebeurt een vaste tijd na de start van een reeks blokken (de zone bepaalt hoe lang, in de Boekentoren 30 minuten). Omdat een reeks bij elk blok kan beginnen, gebeurt dat de hele dag door. Daarnaast annuleren mensen overdag hun reservatie.",
        "De app kijkt ongeveer elke minuut naar de bezetting die blokmap.com voor iedereen toont, en rond die vervalmomenten om de 10 seconden.",
    ]),
    ("Hoe verdeelt Blokmap de plaatsen? (wachtzaal en loting)", &[
        "Een kwartier vóór het officiële startuur opent de **wachtzaal** (bv. 08:45 voor 09:00). Wie in die periode reserveert, komt in een **wachtrij** (status \"In de wachtrij\"). Op het startuur verdeelt Blokmap de plaatsen onder iedereen in die wachtrij. De site toont daar zelf een aftelklok voor de **loting**.",
        "Na het startuur geldt: wie eerst komt, eerst maalt, voor wat er nog over is. De app stuurt je aanvraag meteen bij de opening van de wachtzaal, zodat je zeker in de wachtrij zit. Een plaats kan niemand garanderen: zijn er meer aanvragen dan plaatsen, dan beslist de loting.",
    ]),
    ("Waarom moet ik inloggen? Is dat veilig?", &[
        "Om voor jou te reserveren heeft de app jouw \"inlogbewijs\" (cookies) nodig. Met de knop **Inloggen op Blokmap** opent de echte Blokmap-site hier in de app (in een eigen, afgeschermd venster, los van je gewone browser). Je logt in zoals altijd, ook met Google of je UGent-account. Zodra je ingelogd bent, neemt de app alleen dat bewijs over. Je wachtwoord ziet de app nooit.",
        "Weigert Google of Microsoft de login in de app? Kies dan bij **Lukt het niet?** voor het Edge-venster of voor de handmatige manier.",
        "Dat bewijs blijft op je eigen pc (in **%LOCALAPPDATA%\\BlokmapReserveren**) en wordt alleen naar blokmap.com gestuurd. Klik je op **Uitloggen**, dan wordt het gewist.",
    ]),
    ("Wat zijn cookies?", &[
        "Een cookie is een klein bestandje dat je browser bewaart als je inlogt. Het werkt als een toegangsbadge: zolang je het hebt, weet Blokmap dat jij het bent. Daarom: deel je cookies met **niemand**.",
    ]),
    ("\"Automatisch\" of \"In dit venster wachten\"?", &[
        "**Automatisch**: de app maakt een Windows-taak die hem 10 minuten vóór de opening zelf start. Lukt die start niet, dan probeert Windows het nog een paar keer opnieuw, tot enkele minuten na de opening (ruim voor de loting). Je mag de app sluiten. De app houdt je pc tot dan wakker.",
        "**In dit venster wachten**: laat het venster gewoon open (minimaliseren mag); je ziet een aftelklok.",
        "In beide gevallen: **pc aan, aan de stroom, niet afsluiten, niet herstarten en niet afmelden** (vergrendelen mag wel). Een laptop met de klep dicht op batterij gaat vaak toch slapen. Sluit hem dus aan op de lader.",
    ]),
    ("Moet mijn pc aan blijven?", &[
        "Ja. De app draait op jouw pc. Staat die uit of slaapt hij op het moment zelf, dan kan er niets gebeuren. Tip: laat hem 's nachts aan de lader liggen en zet de klep open of zorg dat je laptop niet slaapt met de klep dicht.",
    ]),
    ("Kan ik meerdere dagen tegelijk plannen?", &[
        "Ja, als hun reservatie op **hetzelfde moment** opent (dat staat onder elke dag, bv. \"opent zo 6 dec, 08:45\"). Klik alle dagen aan die je wil. Je kiest daarna één keer je blokken; die gelden voor elke gekozen dag. De app stuurt per dag een aparte aanvraag: lukt de ene dag niet, dan gaan de andere gewoon door.",
        "Dagen die op een ander moment openen, plan je later apart: de app onthoudt één planning tegelijk.",
    ]),
    ("Kies ik zelf mijn tafel?", &[
        "Je plaats niet, maar je kan wel een **voorkeur voor zones** opgeven (in de Boekentoren is elke tafel een zone). In stap 2 (**Extra's**) klik je tot 6 zones aan, in volgorde van voorkeur: op het **grondplan** (zo zie je waar ze liggen; met \"Groter tonen\" zie je het hele plan) of in de lijst eronder. Grijze vlakken op het plan kan je op je gekozen dag niet kiezen. Blokmap zoekt eerst een plaats in je eerste keuze, dan in de volgende. Zijn ze allemaal vol, dan krijg je een plaats in een andere zone: een voorkeur kost je dus geen plaats.",
        "Kies je niets, dan is elke zone goed. Aanvaardt Blokmap je voorkeur om een of andere reden niet, dan vraagt de app meteen opnieuw aan zonder voorkeur. Na de verdeling zie je hier (en op blokmap.com) waar je zit.",
    ]),
    ("Kan ik samen met vrienden reserveren?", &[
        "Ja, als jullie op Blokmap **bevriend** zijn (buddies). In stap 2 (**Extra's**) vink je ze aan, **hoogstens 5**, net zoals op de site. Jij reserveert dan voor de hele groep, naast elkaar als het kan. Zij hoeven zelf niets te reserveren, maar inchecken doet ieder voor zich. Je vrienden moeten deze app dan niet ook gebruiken voor dezelfde blokken, anders krijg je dubbele aanvragen.",
        "Lukt het niet met de groep (bv. groep te groot of een vriend heeft al een plaats), dan probeert de app het automatisch voor jou alleen.",
    ]),
    ("Hoe check ik in?", &[
        "Ter plaatse scan je de **QR-code** met je gsm (blokmap.com, ingelogd), bv. op een scherm aan de ingang. Eén scan volstaat voor een hele reeks aansluitende blokken.",
        "Wanneer dat kan, hangt af van de zone: meestal van een halfuur vóór tot een halfuur na de start van je eerste blok. Bij **Mijn reservaties** zie je per reeks tot wanneer. Ben je te laat? Scan toch: is er nog een plaats vrij, dan krijg je die. Zones zonder check-in vragen geen scan.",
    ]),
    ("Wat als ik niet kom opdagen?", &[
        "Check je in een zone met check-in niet op tijd in, dan zet Blokmap je op **afwezig** en komt je plaats vrij voor iemand anders, voor de rest van die reeks blokken. Blokmap houdt dat bij en zegt zelf: als dit vaak gebeurt, kan je uitgesloten worden van reserveren.",
        "Kies dus alleen blokken waarop je echt komt; daarom reserveert de app alleen dagen die jij kiest. Kan je toch niet? **Annuleer** op tijd, in de app bij **Mijn reservaties** of op blokmap.com. Dan kan iemand anders je plaats gebruiken.",
    ]),
    ("Hoe annuleer ik?", &[
        "In de app: open bovenaan **Mijn reservaties**. Bij elke reeks blokken staat **Annuleren**; je vinkt aan welke blokken weg mogen (of kiest **Alle blokken**) en bevestigt. Ben je ingecheckt en wil je vroeger naar huis, dan staat er **Ik vertrek vroeger**: zo geef je de blokken vrij die nog moeten beginnen.",
        "Annuleren kan je niet ongedaan maken: je plaats komt meteen vrij voor iemand anders. Reserveerde je samen met vrienden, dan annuleert de app alleen jouw reservatie; of Blokmap die van hen laat staan, is niet zeker. Laat het hen weten. Op blokmap.com kan het ook, bij \"Mijn reservaties\".",
    ]),
    ("Wat doet de Incheckwacht?", &[
        "Ze let op je check-in. Je zet ze aan onderaan **Mijn reservaties**. Op **Waarschuwen** krijg je een Windows-melding een kwartier voor je check-in sluit, als je dan nog niet ingecheckt bent. Op **Waarschuwen en vrijgeven** geeft de app daarna ook zelf het eerstvolgende blok vrij, 3, 5 of 10 minuten voor het einde van de check-in, zodat iemand anders het kan gebruiken. De blokken erna blijven staan: daarvoor check je in rond de start van het volgende blok, en de app waarschuwt je opnieuw. De melding zegt om hoe laat en welk blok. Kan de app die melding niet tonen, dan geeft hij niets vrij; verbergt Windows ze (bv. met Niet storen), dan merkt de app dat niet en geeft hij toch vrij. Kom je toch nog? Kies bij die reservatie **Niet vrijgeven**: dan geeft de app niets vrij, maar inchecken moet je wel nog op tijd.",
        "De wacht werkt alleen terwijl de app draait of door Windows gestart wordt. Ze kijkt dan naar al je reservaties van deze en volgende week, ook die van blokmap.com of je gsm. Reservaties samen met vrienden, en reservaties waarover de app iets niet zeker weet (bv. wanneer je check-in precies sluit), geeft ze nooit zelf vrij: daarvoor krijg je alleen de melding. Weet de app niet tot wanneer je kan inchecken, dan krijg je bij de start één melding. In zones zonder check-in is er niets te bewaken.",
        "Met **Ook als de app gesloten is** start Windows de app vlak voor het moment zelf (een Windows-taak) en wekt hij je pc uit slaapstand. Laat je pc dan aan de stroom.",
    ]),
    ("Kan de app voor mij inchecken?", &[
        "Nee. Inchecken doe je ter plaatse door de QR-code te scannen, en die code is beveiligd. De app kan dat niet en probeert het ook niet. Wat hij wel kan: je waarschuwen voor je check-in sluit en, als je dat wil, je eerstvolgende blok vrijgeven als je niet komt (de **Incheckwacht**).",
    ]),
    ("Wat doet \"Test of alles klaar staat\"?", &[
        "De app kijkt na of je ingelogd bent en of je login geldig blijft tot de reservatie opent, of je blokken en voorkeurzones nog bestaan, of de klok van je pc juist staat en of je laptop aan de stroom hangt. Daarna doet hij een **proefaanvraag**: Blokmap weigert die nog omdat de reservatie niet open is, maar zo weet je dat de aanvraag zelf klopt. Er wordt niets gereserveerd.",
        "Je vindt de knop in stap 3 (**Starten**), vóór je plant, en daarna op het scherm waar je de reservatie opvolgt (dan kijkt hij ook de automatische start na).",
    ]),
    ("Waarom zie ik vandaag of dit weekend niet?", &[
        "Dat is een veiligheid. Je kan alleen dagen kiezen waarvan de reservatie nog moet openen. Zo kan de app nooit per ongeluk een dag reserveren die al open is.",
    ]),
    ("Windows zegt \"Windows heeft uw pc beveiligd\"", &[
        "Windows (SmartScreen) toont die melding bij apps die nog weinig mensen gedownload hebben. Klik op **Meer informatie** → **Toch uitvoeren**. Doe dit alleen met de exe van de officiële GitHub-pagina (github.com/Maxikozie/blokmap-snipe).",
        "Meldt je virusscanner de app als gevaarlijk? Dat is een vals alarm dat vaker voorkomt bij kleine, nieuwe programma's. De exe wordt op GitHub gebouwd, rechtstreeks uit de openbare broncode. Bij elke release staat een SHA-256-controlegetal waarmee je kan nagaan dat je exe dezelfde is.",
    ]),
    ("Hoe krijg ik een nieuwe versie?", &[
        "Bij het openen vraagt de app aan GitHub wat de nieuwste versie is. Daarbij wordt niets over jou verstuurd. Is er een nieuwere, dan staat bovenaan **Bijwerken naar …**. Klik erop: de app downloadt de nieuwe versie van GitHub, controleert ze met het controlegetal van de release, zet ze op dezelfde plaats en start opnieuw.",
        "Je login, instellingen en planning blijven gewoon: de Windows-taak start dezelfde exe, die nu de nieuwe versie is. Tijdens een reservatie kan je niet bijwerken.",
        "Lukt bijwerken niet (bv. omdat de exe in een map staat waar je niet mag schrijven), dan opent de releasepagina en download je de nieuwe exe zelf. Had je dan al een planning, open de nieuwe exe en plan opnieuw. Wil je niet dat de app zoekt? Zet het hieronder uit.",
    ]),
    ("Het is misgegaan. Wat nu?", &[
        "Open blokmap.com en reserveer meteen zelf; na de loting kan je vaak nog vrije plaatsen nemen. Klap onderaan het opvolgscherm **Wat gebeurt er?** open: daar zie je wat de app deed. Bij elke stap onder **Verloop** staat een kleine uitleg als je erover beweegt. Het volledige logboek staat in **%LOCALAPPDATA%\\BlokmapReserveren\\log.txt**.",
    ]),
    ("Werkt dit voor andere bibliotheken?", &[
        "Ja, voor elke Blokmap-locatie met reservaties: kies ze in stap 1 bij \"Locatie\".",
    ]),
];

pub fn show(ctx: &Context, open: &mut bool, sel: &mut usize, update: Option<&str>) {
    let p = pal(ctx);
    let screen = ctx.content_rect();
    let w = (screen.width() - 64.0).min(720.0);
    let h = (screen.height() - 150.0).clamp(200.0, 600.0);
    let mut close = false;
    let r = egui::Modal::new(egui::Id::unique("faq"))
        .backdrop_color(Color32::from_black_alpha(if p.dark { 150 } else { 90 }))
        .frame(egui::Frame::new().fill(p.surface).stroke(Stroke::new(1.0, p.line)).corner_radius(egui::CornerRadius::same(R_MODAL)).inner_margin(egui::Margin::same(24)).shadow(float_shadow(&p)))
        .show(ctx, |ui| {
            ui.set_width(w);
            ui.horizontal(|ui| {
                text(ui, "Hoe werkt het?", bold(18.0), p.text);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Sluiten", Btn::Plain, false, true).clicked() { close = true; }
                });
            });
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(h).min_scrolled_height(h).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // Een net geopende vraag (ook een vraag onderaan) helemaal in beeld schuiven.
                let last_id = egui::Id::unique("faq-last-open");
                let last: Option<usize> = ui.ctx().data(|d| d.get_temp(last_id));
                for (i, (q, paras)) in FAQ.iter().enumerate() {
                    let is_open = *sel == i;
                    let galley = ui.painter().layout_no_wrap((*q).to_owned(), sb(14.0), Color32::PLACEHOLDER);
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y + 22.0), Sense::click());
                    if resp.hovered() { ui.painter().rect_filled(rect, R, p.surface2); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                    ui.painter().galley(egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
                    let ir = egui::Rect::from_center_size(egui::pos2(rect.right() - 18.0, rect.center().y), egui::Vec2::splat(12.0));
                    icon(ui.painter(), ir, if is_open { Icon::ChevUp } else { Icon::ChevDown }, if is_open || resp.hovered() { p.text } else { p.muted }, 1.6);
                    if resp.clicked() { *sel = if is_open { usize::MAX } else { i }; }
                    if is_open {
                        let a = egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 22, top: 2, bottom: 12 }).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 9.0;
                            for t in paras.iter() { para(ui, t, 13.5, p.muted); }
                        }).response.rect;
                        // Alleen onthouden wat echt getekend werd: een klik zet `sel` pas na dit beeld.
                        if last != Some(i) { ui.scroll_to_rect(rect.union(a), None); ui.ctx().data_mut(|d| d.insert_temp(last_id, i)); }
                    }
                    if i + 1 < FAQ.len() { hline(ui); }
                }
                if *sel >= FAQ.len() { ui.ctx().data_mut(|d| d.insert_temp(last_id, usize::MAX)); }
            });
            hline(ui);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                text(ui, &format!("Versie {}", crate::update::short(crate::util::VERSION)), f(12.5), p.muted);
                if let Some(v) = update { text(ui, &format!("· versie {v} is uit"), f(12.5), p.muted); }
                if link(ui, "Wat is er nieuw?", 12.5).clicked() { crate::win::open_url("https://github.com/Maxikozie/blokmap-snipe/releases"); }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let on = crate::update::enabled();
                    if link(ui, if on { "Niet meer zoeken naar nieuwe versies" } else { "Zoek bij het openen naar nieuwe versies" }, 12.5).clicked() { crate::update::set_enabled(!on); }
                });
            });
        });
    if close || r.should_close() { *open = false; }
}
