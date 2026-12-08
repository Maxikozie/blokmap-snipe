//! "Hoe werkt het?": vragen en antwoorden.
use super::theme::*;
use egui::{vec2, Align, Color32, Context, Layout, Sense, Stroke};

const FAQ: &[(&str, &[&str])] = &[
    ("Wat doet deze app precies?", &[
        "Hij doet exact wat jij op blokmap.com zou doen: op het moment dat de reservaties openen, vraagt hij namens jou de gekozen blokken aan. Hij is alleen sneller en vergeet het niet.",
        "Concreet: 90 seconden vooraf ververst hij je login en zet hij zijn klok gelijk met die van Blokmap. Op de seconde dat de wachtzaal opent, stuurt hij je aanvraag (dezelfde aanvraag als de knop \"Reserveren\" op de site). Daarna volgt hij je reservatie op tot je weet of het gelukt is.",
    ]),
    ("Hoe verdeelt Blokmap de plaatsen? (wachtzaal en loting)", &[
        "Een kwartier vóór het officiële startuur opent de **wachtzaal** (bv. 08:45 voor 09:00). Wie in die periode reserveert, komt in een **wachtrij** (status \"In de wachtrij\"). Op het startuur verdeelt Blokmap de plaatsen onder iedereen in die wachtrij. De site toont daar zelf een aftelklok voor de **loting**.",
        "Na het startuur geldt: wie eerst komt, eerst maalt, voor wat er nog over is. De app stuurt je aanvraag meteen bij de opening van de wachtzaal, zodat je zeker in de wachtrij zit. Een plaats kan niemand garanderen: zijn er meer aanvragen dan plaatsen, dan beslist de loting.",
    ]),
    ("Waarom moet ik inloggen? Is dat veilig?", &[
        "Om voor jou te reserveren heeft de app jouw \"inlogbewijs\" (cookies) nodig. Met de knop **Inloggen op Blokmap** opent de echte Blokmap-site hier in de app (in een eigen, afgeschermd venster, los van je gewone browser). Je logt in zoals altijd, ook met Google of je UGent-account. Zodra je ingelogd bent, neemt de app alleen dat bewijs over. Je wachtwoord ziet de app nooit.",
        "Weigert Google of Microsoft de login in de app? Kies dan bij **Lukt het niet?** voor het Edge-venster of voor de handmatige manier.",
        "Alles blijft op je eigen pc (in **%LOCALAPPDATA%\\BlokmapReserveren**) en wordt alleen naar blokmap.com gestuurd. Klik je op **Uitloggen**, dan wordt het gewist.",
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
        "Je plaats niet, maar je kan wel een **voorkeur voor zones** opgeven (in de Boekentoren is elke tafel een zone). Onder de blokken klik je tot 6 zones aan, in volgorde van voorkeur: op het **grondplan** (zo zie je waar ze liggen; met \"Groter tonen\" zie je het hele plan) of in de lijst eronder. Blokmap zoekt eerst een plaats in je eerste keuze, dan in de volgende. Zijn ze allemaal vol, dan krijg je een plaats in een andere zone: een voorkeur kost je dus geen plaats.",
        "Kies je niets, dan is elke zone goed. Aanvaardt Blokmap je voorkeur om een of andere reden niet, dan vraagt de app meteen opnieuw aan zonder voorkeur. Na de verdeling zie je hier (en op blokmap.com) waar je zit.",
    ]),
    ("Kan ik samen met vrienden reserveren?", &[
        "Ja, als jullie op Blokmap **bevriend** zijn (buddies). Onder de blokken vink je ze aan, **hoogstens 5**, net zoals op de site. Jij reserveert dan voor de hele groep. Je vrienden moeten deze app dan niet ook gebruiken voor dezelfde blokken, anders krijg je dubbele aanvragen.",
        "Lukt het niet met de groep (bv. groep te groot of een vriend heeft al een plaats), dan probeert de app het automatisch voor jou alleen.",
    ]),
    ("Wat als ik niet kom opdagen?", &[
        "Dan krijg je een **strike**, per blok. Daarom reserveert de app alleen dagen die jij kiest en waarvan de reservatie nog moet openen. Kan je toch niet? Annuleer op blokmap.com bij \"Mijn reservaties\".",
    ]),
    ("Hoe check ik in?", &[
        "In de bib scan je de **QR-code op je tafel** met je gsm (blokmap.com, ingelogd). Dat kan vanaf 5 minuten vóór tot 30 minuten na de start van je blok. Check je niet in, dan telt dat als niet komen opdagen.",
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
        "Open blokmap.com en reserveer meteen zelf; na de loting kan je vaak nog vrije plaatsen nemen. Bij \"Wat gebeurt er? → Details tonen\" zie je wat de app deed. Het volledige logboek staat in **%LOCALAPPDATA%\\BlokmapReserveren\\log.txt**.",
    ]),
    ("Werkt dit voor andere bibliotheken?", &[
        "Ja, voor elke Blokmap-locatie met reservaties: kies ze bovenaan bij \"Locatie\".",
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
                        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 22, top: 2, bottom: 12 }).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 9.0;
                            for t in paras.iter() { para(ui, t, 13.5, p.muted); }
                        });
                    }
                    if i + 1 < FAQ.len() { hline(ui); }
                }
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
