//! Screenshot mode (`quickrs --screenshots DIR`): sets the window to an exact physical size, shows each page in
//! each theme, lets it settle, captures the frame (eframe's screenshot command) and saves a PNG, then quits. Used
//! to compare the screens with the Python app's (P5.6, PLAN.md section 3). Run it with QUICKRS_DATA pointing at a
//! scratch folder (a config.json with library_dirs, and a copy of userdata.json) so nothing of yours changes; no
//! sound device is opened. QUICKRS_SHOTS (comma-separated parts of names) takes only some of the shots.
//!
//! QUICKRS_SHOT_SEQ="t0:t1:fps" (or a list "t1,t2,...") renders each shot as a frame sequence instead: the song held at t0, t0 + 1/fps, ...
//! t1 (`shotclock`, never the wall clock), one PNG a frame (`frame_00000.png` for a single shot, else
//! `<name>_00000.png`). With it, a name in QUICKRS_SHOTS that matches a shot exactly takes only that shot, and
//! QUICKRS_SHOT_JUDGE=hit|late|early|miss judges each note so as it reaches the now-line. `tools/hwclip.py` runs one
//! and puts it beside a reference video.
//!
//! Each shot (not a sequence's frames) also gets `<name>.layout.json`, the layout checker's report on the frame captured
//! (`layoutcheck`, P54.15): overlapping or cut text, stretched art, text under the floor.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Event, UserData, ViewportCommand};
use qrs_ui::theme::ThemeName;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Gallery,
    Home,
    Library,
    LibrarySelected,
    Picker,
    Search,
    Player,
    PlayerControls,
    PlayerSelection,
    Results,
    /// The settings panel over the player, on this section.
    Settings(&'static str),
    /// Home with a device notice and the "Use this guitar?" offer.
    DeviceOffer,
    /// The player with the Pedalboard tile first (on the pedalboard tone, P14).
    PlayerBoard,
    /// Home with the quickRS Widget drawn on it (its own window otherwise), staged (`notewidget::Stage::from_name`):
    /// "neck", "all" (naming Am7, P24.3), "hold_one", "hold_four" (P52.4), "note", "first", "short", "large",
    /// "agree", "whole" (P54.25).
    NoteWidget(&'static str),
    /// Home with the first-time setup over it on a page (P23.14; `FirstSetup::staged`): "look", "guitar",
    /// "guitar_<step>" (a step of the guitar setup inside it), "widget", "folders", "done".
    Setup(&'static str),
    /// The library in a state: "menu" (the playlist menu), "newpl" (the name box), "fav", "loading", "licks" (the
    /// Saved licks page, with three made up when there are none).
    Lib(&'static str),
    /// The player in a state (see `PlayerView::prepare_shot`).
    PlayerAt(&'static str),
    /// Home with the "run the setup again?" card of a start after an update (P37.15).
    HomeNew,
    /// Home with something standing in the way of playing (no guitar input: the hero's warning, P54.13).
    HomeWarning,
    /// Home with the loop left in the Carry on song offered again (`left_loop` set as `keep_left_loop` writes it).
    HomeLoop,
    /// Home with the AMP ROOM button staged: "play" (a level and a note), "hot" (clipping), "hover" (P22.1).
    HomeAmp(&'static str),
    /// The amp room in one of its states (`room::page::shots::ALL`).
    Room(&'static str),
}

impl Page {
    /// Shown with no songs and no song folder at all.
    pub fn no_songs(self) -> bool {
        matches!(self, Page::Lib("home_empty") | Page::Setup("done_empty"))
    }

    pub fn is_player(self) -> bool {
        matches!(
            self,
            Page::Player
                | Page::PlayerControls
                | Page::PlayerSelection
                | Page::Results
                | Page::Settings(_)
                | Page::PlayerBoard
                | Page::PlayerAt(_)
        )
    }
}

pub struct Shot {
    pub name: String,
    pub theme: ThemeName,
    pub page: Page,
    /// The pointer over a control, in the Python shots' pixels at 1440 x 900, and whether it's pressed.
    pub pointer: Option<(f32, f32, bool)>,
}

/// The pointer shots (tools/parity/py_shots.py POINTER_SHOTS): (name, page, (x, y) at 1440 x 900, pressed).
const POINTER_SHOTS: [(&str, Page, (f32, f32), bool); 12] = [
    ("50_home_play_hover", Page::Home, (727.0, 347.0), false),
    ("51_home_play_down", Page::Home, (727.0, 347.0), true),
    ("52_home_cover_hover", Page::Home, (397.0, 560.0), false),
    ("53_side_hover", Page::Home, (150.0, 249.0), false),
    ("54_lib_row_hover", Page::Library, (700.0, 378.0), false),
    ("55_lib_sort_hover", Page::Library, (1340.0, 54.0), false),
    ("56_player_fwd_hover", Page::Player, (196.0, 833.0), false),
    ("57_player_gem_down", Page::Player, (127.0, 833.0), true),
    ("58_player_part_hover", Page::Player, (864.0, 54.0), false),
    ("59_player_controls_hover", Page::Player, (1225.0, 831.0), false),
    (
        "60_settings_nav_hover",
        Page::Settings("audio"),
        (240.0, 272.0),
        false,
    ),
    (
        "61_settings_done_down",
        Page::Settings("audio"),
        (1253.0, 80.0),
        true,
    ),
];

/// A page is shot no sooner than this after it's up (animations are timed, not counted in frames).
const SETTLE: Duration = Duration::from_millis(2500);

pub struct Shots {
    dir: PathBuf,
    target: (u32, u32),
    plan: Vec<Shot>,
    i: usize,
    frames: u32,
    /// When the frames began to count.
    since: Instant,
    waiting: bool,
    resize_tries: u32,
    /// QUICKRS_SHOT_SEQ: the frames' song times, and the frame being captured while one runs.
    seq: Option<Vec<f64>>,
    seq_k: Option<u64>,
}

impl Shots {
    /// `theme`: take every shot in this theme (as the Python tool's `--theme`), without the per-theme extras.
    pub fn new(dir: PathBuf, target: (u32, u32), theme: Option<ThemeName>) -> Shots {
        let mut plan = Vec::new();
        for th in ThemeName::ALL {
            plan.push(Shot {
                name: format!("gallery-{}", th.key()),
                theme: th,
                page: Page::Gallery,
                pointer: None,
            });
        }
        // the Python app's shots (tools/parity/py_shots.py), in its order and with its names, then quickRS's own
        let mid = ThemeName::Midnight;
        let py: [(&str, Page); 44] = [
            ("00_home", Page::Home),
            ("01_library", Page::Library),
            ("02_library_selected", Page::LibrarySelected),
            ("03_picker", Page::Picker),
            ("04_playlist_menu", Page::Lib("menu")),
            ("05_new_playlist", Page::Lib("newpl")),
            ("06_library_favourites", Page::Lib("fav")),
            ("07_loading", Page::Lib("loading")),
            ("08_count_in", Page::PlayerAt("countin")),
            ("10_player", Page::Player),
            ("11_player_guitar_neck", Page::PlayerAt("neck")),
            ("12_tiles_tuner", Page::PlayerAt("tiles_tuner")),
            ("12d_tile_hover", Page::PlayerAt("tile_hover")),
            ("12c_tiles_scrolled", Page::PlayerAt("tiles_scrolled")),
            ("13_selection_loop", Page::PlayerSelection),
            ("13b_selection_slow", Page::PlayerAt("sel_slow")),
            ("13c_zoomed_out", Page::PlayerAt("zoomed_out")),
            ("13d_sections", Page::PlayerAt("sections")),
            ("13e_selection_track", Page::PlayerAt("sel_track")),
            ("13v_selection_top", Page::PlayerAt("sel_top")),
            ("13v_selection_full", Page::PlayerAt("sel_full")),
            ("13f_scrolled_lock", Page::PlayerAt("scrolled_lock")),
            ("13g_zoom", Page::PlayerAt("zoom")),
            ("13h_back_tip", Page::PlayerAt("back_tip")),
            ("14_controls", Page::PlayerControls),
            ("14b_controls_sound", Page::PlayerAt("controls_sound")),
            ("14e_controls_a4", Page::PlayerAt("controls_a4")),
            ("15_paused", Page::PlayerAt("paused")),
            ("16_toast", Page::PlayerAt("toast")),
            ("17_slowing_down", Page::PlayerAt("slowing")),
            ("20_settings_audio", Page::Settings("audio")),
            ("20_settings_tone", Page::Settings("tone")),
            ("20_settings_display", Page::Settings("display")),
            ("20_settings_practice", Page::Settings("practice")),
            ("20_settings_library", Page::Settings("library")),
            ("30_results", Page::Results),
            ("31_results_practice", Page::PlayerAt("results_practice")),
            ("31b_results_offer", Page::PlayerAt("results_offer")),
            // (P61.13: a run not heard, and the next step at 0, 70 and 95%)
            ("31c_results_unheard", Page::PlayerAt("results_unheard")),
            ("31d_results_0", Page::PlayerAt("results_0")),
            ("31e_results_70", Page::PlayerAt("results_70")),
            ("31f_results_95", Page::PlayerAt("results_95")),
            // (a run with the input gone for a while: a part run)
            ("31i_results_gap", Page::PlayerAt("results_gap")),
            ("32_no_audio", Page::PlayerAt("no_audio")),
        ];
        let own: [(&str, Page, ThemeName); 223] = [
            // (P61 R2: a new best at full speed; Home with no songs at all)
            ("31j_results_best", Page::PlayerAt("results_best"), mid),
            ("00e_home_empty", Page::Lib("home_empty"), mid),
            ("90i2_first_setup_done_empty", Page::Setup("done_empty"), mid),
            ("90i3_first_setup_done_all", Page::Setup("done_all"), mid),
            // P61: states no shot had shown
            ("31g_results_noinput", Page::PlayerAt("results_unheard"), mid),
            (
                "31h_results_offer_limit",
                Page::PlayerAt("results_offer_limit"),
                mid,
            ),
            ("16d_toast_noinput", Page::PlayerAt("toast_noinput"), mid),
            ("15b_paused_ask", Page::PlayerAt("paused"), mid),
            ("12t_setup_ask", Page::PlayerAt("setup_end"), mid),
            ("16e_toast_climb", Page::PlayerAt("toast_climb"), mid),
            ("16f_toast_climb_up", Page::PlayerAt("toast_climb_up"), mid),
            ("16g_toast_mastered", Page::PlayerAt("toast_mastered"), mid),
            ("33b_review_late", Page::PlayerAt("review_late"), mid),
            // the play column (P57.18, D763): every tile opened (three show, the rest are chips; it never scrolls),
            // and the default column paused
            ("12u_tiles_budget", Page::PlayerAt("tiles_budget"), mid),
            (
                "12u_tiles_budget-daylight",
                Page::PlayerAt("tiles_budget"),
                ThemeName::Daylight,
            ),
            (
                "12u_tiles_budget-graphite",
                Page::PlayerAt("tiles_budget"),
                ThemeName::Graphite,
            ),
            ("12u_tiles_paused", Page::PlayerAt("tiles_paused"), mid),
            // the score line's whole body, floating over the column under the pointer (P57.19)
            ("12v_score_hover", Page::PlayerAt("score_hover"), mid),
            (
                "12v_score_hover-daylight",
                Page::PlayerAt("score_hover"),
                ThemeName::Daylight,
            ),
            // the Setup key while paused (P57.17, D732): its U, and the dot of a song in another tuning
            ("12u_setup_dot", Page::PlayerAt("paused_dot"), mid),
            (
                "12u_setup_dot-daylight",
                Page::PlayerAt("paused_dot"),
                ThemeName::Daylight,
            ),
            // the Setup page (P57.16, D735): the tuner at its top, the input, the rig and the output; paused, with
            // its key showing; in each theme
            ("12t_setup", Page::PlayerAt("setup"), mid),
            ("12t_setup_turbo", Page::PlayerAt("setup_turbo"), mid),
            ("12t_setup-daylight", Page::PlayerAt("setup"), ThemeName::Daylight),
            ("12t_setup-graphite", Page::PlayerAt("setup"), ThemeName::Graphite),
            ("12t_setup_paused", Page::PlayerAt("setup_paused"), mid),
            ("12t_setup_end", Page::PlayerAt("setup_end"), mid),
            (
                "12t_setup_end-daylight",
                Page::PlayerAt("setup_end"),
                ThemeName::Daylight,
            ),
            // sight reading on the tab page (P44.1): notation over the tab, and notation only
            ("13p_tab_both", Page::PlayerAt("tab_both"), mid),
            ("13p_tab_staff", Page::PlayerAt("tab_staff"), mid),
            // the tuner's faces (P48.3), one launch for all five
            ("12f_tuner_arc", Page::PlayerAt("tuner_face_arc"), mid),
            ("12f_tuner_needle", Page::PlayerAt("tuner_face_needle"), mid),
            ("12f_tuner_strobe", Page::PlayerAt("tuner_face_strobe"), mid),
            ("12f_tuner_pedal", Page::PlayerAt("tuner_face_pedal"), mid),
            ("12f_tuner_digital", Page::PlayerAt("tuner_face_digital"), mid),
            ("20_settings_display_end", Page::Settings("display_end"), mid),
            // the highway's streak readout (D144): x4 on a 60-note streak, and Daylight
            ("13o_highway_streak", Page::PlayerAt("highway_streak"), mid),
            (
                "13o_highway_streak-daylight",
                Page::PlayerAt("highway_streak"),
                ThemeName::Daylight,
            ),
            // the highway's techniques (P37.6d): the notes ahead given one family each, to judge how they read
            ("13m_highway_bends", Page::PlayerAt("hwtech_bends"), mid),
            ("13m_highway_slides", Page::PlayerAt("hwtech_slides"), mid),
            ("13m_highway_mutes", Page::PlayerAt("hwtech_mutes"), mid),
            ("13m_highway_harmonics", Page::PlayerAt("hwtech_harmonics"), mid),
            ("13m_highway_tremolo", Page::PlayerAt("hwtech_tremolo"), mid),
            ("13m_highway_slap", Page::PlayerAt("hwtech_slap"), mid),
            ("13m_highway_taps", Page::PlayerAt("hwtech_taps"), mid),
            // the note size (D143): further, and closer
            ("13n_highway_size85", Page::PlayerAt("highway_size85"), mid),
            ("13n_highway_size150", Page::PlayerAt("highway_size150"), mid),
            ("13n_highway_size180", Page::PlayerAt("highway_size180"), mid),
            // the lamps' row centred under the tab (P37.11): a loop's and ear mode's chips (P54.6), and no mode on
            ("37d_lamps_row", Page::PlayerAt("lamps"), mid),
            ("37e_chips_none", Page::PlayerAt("chips_none"), mid),
            // the row's three keys (P54.26): all on, and note by note's and rec's under the pointer
            ("37f_row_keys_on", Page::PlayerAt("keys_on"), mid),
            ("37g_nbn_key_hover", Page::PlayerAt("nbn_hover"), mid),
            ("37h_rec_key_hover", Page::PlayerAt("rec_hover"), mid),
            (
                "37d_lamps_row-daylight",
                Page::PlayerAt("lamps"),
                ThemeName::Daylight,
            ),
            // the footer's restart and review keys (P37.8), hovered, and the review key's menu
            ("37_restart_hover", Page::PlayerAt("restart_hover"), mid),
            ("37b_review_key_menu", Page::PlayerAt("review_key"), mid),
            ("37c_review_key_none", Page::PlayerAt("review_key_none"), mid),
            (
                "37_restart_hover-daylight",
                Page::PlayerAt("restart_hover"),
                ThemeName::Daylight,
            ),
            (
                "37b_review_key_menu-daylight",
                Page::PlayerAt("review_key"),
                ThemeName::Daylight,
            ),
            (
                "37c_review_key_none-daylight",
                Page::PlayerAt("review_key_none"),
                ThemeName::Daylight,
            ),
            // the controls' View tab (P35.1; Practise is 14_controls, Sound 14b), and the three in Daylight
            ("14c_controls_view", Page::PlayerAt("controls_view"), mid),
            ("14_controls-daylight", Page::PlayerControls, ThemeName::Daylight),
            (
                "14b_controls_sound-daylight",
                Page::PlayerAt("controls_sound"),
                ThemeName::Daylight,
            ),
            (
                "14c_controls_view-daylight",
                Page::PlayerAt("controls_view"),
                ThemeName::Daylight,
            ),
            (
                "14c_controls_view-graphite",
                Page::PlayerAt("controls_view"),
                ThemeName::Graphite,
            ),
            // the run's review (P29.1)
            ("33_review", Page::PlayerAt("review"), mid),
            ("34_review_spot", Page::PlayerAt("review_spot"), mid),
            ("35_review_continuous", Page::PlayerAt("review_continuous"), mid),
            (
                "35i_continuous_mastered",
                Page::PlayerAt("continuous_mastered"),
                mid,
            ),
            ("35h_hw_continuous", Page::PlayerAt("hw_continuous"), mid),
            ("36_review_history", Page::PlayerAt("review_history"), mid),
            ("37_review_fewer", Page::PlayerAt("review_fewer"), mid),
            ("37b_review_fewer_set", Page::PlayerAt("review_fewer_set"), mid),
            // the library with no songs: its card and Add a folder (P54.7)
            ("01e_library_empty", Page::Lib("empty"), mid),
            (
                "01e_library_empty-daylight",
                Page::Lib("empty"),
                ThemeName::Daylight,
            ),
            // setup (P20.2): Settings > Library's folders and keys
            ("91_settings_library_folders", Page::Settings("library"), mid),
            ("91b_settings_library_keys", Page::Settings("library_keys"), mid),
            (
                "91c_settings_library_keys-daylight",
                Page::Settings("library_keys"),
                ThemeName::Daylight,
            ),
            ("20b_settings_input_level", Page::Settings("audio_level"), mid),
            // (D940: an input quickRS can't tell, staged on the stand-in: asked, and why you can't hear it)
            ("20h_ask_toast_home", Page::Home, mid),
            ("20h_settings_ask_sound", Page::Settings("sound"), mid),
            ("20h_settings_ask_level", Page::Settings("audio_level"), mid),
            ("20h_settings_ask_kind", Page::Settings("setup_kind"), mid),
            ("20h_settings_ask_done", Page::Settings("setup_done"), mid),
            ("20h_first_setup_ask", Page::Setup("guitar_kind"), mid),
            ("20d_settings_low_latency", Page::Settings("audio_lowlat"), mid),
            // (issue #1: All devices open, where an ASIO driver left out is said; QUICKRS_ASIO_CRASH=<driver> shows one)
            ("20f_settings_all_devices", Page::Settings("audio_devices"), mid),
            ("20c_settings_updates", Page::Settings("updates"), mid),
            // the settings redesign (P35, D92): the new pages, and each in Daylight
            ("20_settings_timing", Page::Settings("timing"), mid),
            // (P54.5: Display's More looks open, where the Custom tone's knobs were: the amp room edits tones)
            ("20e_settings_display_more", Page::Settings("display_more"), mid),
            ("20_settings_about", Page::Settings("about"), mid),
            // (release 0.6.0: About at its end, YOUR DATA · BACKUPS, for the public docs' updates picture)
            ("20d_settings_about_end", Page::Settings("about_end"), mid),
            // P52.3: the note widget's settings (a card on Display since P54.5)
            ("20g_settings_widget", Page::Settings("widget"), mid),
            ("20t_settings_tuner", Page::Settings("display_tuner"), mid),
            ("20p_settings_experimental", Page::Settings("experimental"), mid),
            // (P61.19, P61.20: the keyboard's ring on a row; the search's results and its empty one)
            ("20p_cursor_sound", Page::Settings("cursor_sound"), mid),
            ("20p_cursor_timing", Page::Settings("cursor_timing"), mid),
            ("20p_cursor_display", Page::Settings("cursor_display"), mid),
            ("20p_find_delay", Page::Settings("find_delay"), mid),
            ("20p_find_nothing", Page::Settings("find_xyz"), mid),
            (
                "20_settings_sound-daylight",
                Page::Settings("sound"),
                ThemeName::Daylight,
            ),
            (
                "20_settings_timing-daylight",
                Page::Settings("timing"),
                ThemeName::Daylight,
            ),
            (
                "20_settings_tone-daylight",
                Page::Settings("tone"),
                ThemeName::Daylight,
            ),
            (
                "20_settings_display-daylight",
                Page::Settings("display"),
                ThemeName::Daylight,
            ),
            (
                "20_settings_library-daylight",
                Page::Settings("library"),
                ThemeName::Daylight,
            ),
            (
                "20_settings_about-daylight",
                Page::Settings("about"),
                ThemeName::Daylight,
            ),
            ("18_indicators", Page::PlayerAt("indicators"), mid),
            ("19_shortcuts", Page::PlayerAt("shortcuts"), mid),
            // finding the selection (P54.18): the hint over a bar, the right-click menu on a bar, on the selection,
            // on the seek bar
            ("13s_tab_hint", Page::PlayerAt("tab_hint"), mid),
            ("13s_tab_menu", Page::PlayerAt("tab_menu"), mid),
            ("13s_tab_menu_sel", Page::PlayerAt("tab_menu_sel"), mid),
            ("13s_seek_menu", Page::PlayerAt("seek_menu"), mid),
            (
                "13s_tab_menu-daylight",
                Page::PlayerAt("tab_menu"),
                ThemeName::Daylight,
            ),
            (
                "13s_tab_hint-daylight",
                Page::PlayerAt("tab_hint"),
                ThemeName::Daylight,
            ),
            ("13h_tab_tools", Page::PlayerAt("tab_tools"), mid),
            ("13h_tab_tools_hover", Page::PlayerAt("tab_tools_hover"), mid),
            ("13h_part_hover", Page::PlayerAt("part_hover"), mid),
            ("13h_tab_tools_rolled", Page::PlayerAt("tab_tools_rolled"), mid),
            // the toolbar's Tab size key open: zoom, bar width, string spacing in its card (P54.6)
            ("13h_tab_size_pop", Page::PlayerAt("tab_size_pop"), mid),
            (
                "13h_tab_tools-daylight",
                Page::PlayerAt("tab_tools"),
                ThemeName::Daylight,
            ),
            (
                "13h_tab_tools-graphite",
                Page::PlayerAt("tab_tools"),
                ThemeName::Graphite,
            ),
            ("13i_tab_full", Page::PlayerAt("tab_full"), mid),
            ("13j_tab_compact", Page::PlayerAt("tab_compact"), mid),
            ("13k_tab_shape", Page::PlayerAt("tab_shape"), mid),
            // bars the same width (P54.27, D457), with the staff over the tab too
            ("13m_tab_even", Page::PlayerAt("tab_even"), mid),
            (
                "13m_tab_even-daylight",
                Page::PlayerAt("tab_even"),
                ThemeName::Daylight,
            ),
            (
                "13m_tab_even-graphite",
                Page::PlayerAt("tab_even"),
                ThemeName::Graphite,
            ),
            ("13m_tab_even_both", Page::PlayerAt("tab_even_both"), mid),
            // a section's start on screen, its chip over the staff (P61.R3)
            ("13p_tab_both_section", Page::PlayerAt("tab_both_section"), mid),
            (
                "13m_tab_both_section_even",
                Page::PlayerAt("tab_both_section_even"),
                mid,
            ),
            // Home with a loop left behind on the song it carries on
            ("00z_home_loop", Page::HomeLoop, mid),
            ("13l_highway", Page::PlayerAt("highway"), mid),
            ("13l_highway_size_pop", Page::PlayerAt("highway_size_pop"), mid),
            ("13l_highway_inverted", Page::PlayerAt("highway_invert"), mid),
            ("13l_highway_full", Page::PlayerAt("highway_full"), mid),
            (
                "13l_highway_full_size_pop",
                Page::PlayerAt("highway_full_size_pop"),
                mid,
            ),
            // the keys' row lit over the highway (P54.34: its light clear of the highway's foot)
            ("13l_highway_keys_on", Page::PlayerAt("highway_keys_on"), mid),
            ("12e_tuner_edit", Page::PlayerAt("tuner_edit"), mid),
            (
                "13l_highway-daylight",
                Page::PlayerAt("highway"),
                ThemeName::Daylight,
            ),
            ("70_board_tile", Page::PlayerBoard, mid),
            ("70b_board_tile-daylight", Page::PlayerBoard, ThemeName::Daylight),
            ("70c_board_tile-graphite", Page::PlayerBoard, ThemeName::Graphite),
            ("72_board_add", Page::PlayerAt("board_add"), mid),
            // the Rig tile's states (P56.4)
            ("70b_board_tile_changed", Page::PlayerAt("board_changed"), mid),
            (
                "70b_board_tile_changed-graphite",
                Page::PlayerAt("board_changed"),
                ThemeName::Graphite,
            ),
            (
                "70b_board_tile_changed-daylight",
                Page::PlayerAt("board_changed"),
                ThemeName::Daylight,
            ),
            ("70c_board_tile_naming", Page::PlayerAt("board_naming"), mid),
            (
                "70c_board_tile_naming-graphite",
                Page::PlayerAt("board_naming"),
                ThemeName::Graphite,
            ),
            (
                "70c_board_tile_naming-daylight",
                Page::PlayerAt("board_naming"),
                ThemeName::Daylight,
            ),
            ("70d_board_tile_saved", Page::PlayerAt("board_saved"), mid),
            (
                "70d_board_tile_saved-graphite",
                Page::PlayerAt("board_saved"),
                ThemeName::Graphite,
            ),
            (
                "70d_board_tile_saved-daylight",
                Page::PlayerAt("board_saved"),
                ThemeName::Daylight,
            ),
            ("70e_board_tile_edited", Page::PlayerAt("board_edited"), mid),
            (
                "70e_board_tile_edited-graphite",
                Page::PlayerAt("board_edited"),
                ThemeName::Graphite,
            ),
            (
                "70e_board_tile_edited-daylight",
                Page::PlayerAt("board_edited"),
                ThemeName::Daylight,
            ),
            ("70f_board_tile_taken", Page::PlayerAt("board_taken"), mid),
            (
                "70f_board_tile_taken-graphite",
                Page::PlayerAt("board_taken"),
                ThemeName::Graphite,
            ),
            (
                "70f_board_tile_taken-daylight",
                Page::PlayerAt("board_taken"),
                ThemeName::Daylight,
            ),
            ("72b_board_sounds", Page::PlayerAt("board_sounds"), mid),
            (
                "72b_board_sounds-graphite",
                Page::PlayerAt("board_sounds"),
                ThemeName::Graphite,
            ),
            (
                "72b_board_sounds-daylight",
                Page::PlayerAt("board_sounds"),
                ThemeName::Daylight,
            ),
            // another tone than the rig on in a song (D1112): the way back, its list, and the song's own over it
            ("72c_board_other", Page::PlayerAt("board_other"), mid),
            ("72d_board_other_list", Page::PlayerAt("board_other_list"), mid),
            (
                "72d_board_other_list-daylight",
                Page::PlayerAt("board_other_list"),
                ThemeName::Daylight,
            ),
            ("72e_board_songs_own", Page::PlayerAt("board_songs_own"), mid),
            ("04_search", Page::Search, mid),
            ("42_saved_licks", Page::Lib("licks"), mid),
            // the rank badges and the Random keys (P37.10)
            ("50_library_ranks", Page::Lib("best"), mid),
            ("51_library_difficulty", Page::Lib("difficulty"), mid),
            ("51b_library_easy", Page::Lib("easy"), mid),
            (
                "50_library_ranks-daylight",
                Page::Lib("best"),
                ThemeName::Daylight,
            ),
            ("50b_library_playlist", Page::Lib("playlist"), mid),
            // P54.20: the sidebar scrolled midway (every group open): the thumb, no arrows past the well
            ("50e_library_side_mid", Page::Lib("side_mid"), mid),
            // P54.20: a word and the key cap after it in a toast (clicked) and a key's flash (pressed)
            ("16b_toast_key", Page::PlayerAt("toast_key"), mid),
            ("16c_flash_key", Page::PlayerAt("flash_key"), mid),
            (
                "50c_library_favourites-daylight",
                Page::Lib("fav"),
                ThemeName::Daylight,
            ),
            (
                "50d_saved_licks-daylight",
                Page::Lib("licks"),
                ThemeName::Daylight,
            ),
            ("44_ear_mode", Page::PlayerAt("ear"), mid),
            ("49_note_by_note", Page::PlayerAt("nbn"), mid),
            (
                "49b_note_by_note_wrong-daylight",
                Page::PlayerAt("nbn_wrong"),
                ThemeName::Daylight,
            ),
            ("40_device_offer", Page::DeviceOffer, mid),
            ("41_note_widget", Page::NoteWidget("neck"), mid),
            ("41b_note_widget_chords", Page::NoteWidget("all"), mid),
            ("41c_note_widget_hold_one", Page::NoteWidget("hold_one"), mid),
            ("41d_note_widget_hold_four", Page::NoteWidget("hold_four"), mid),
            ("41e_note_widget_note_view", Page::NoteWidget("note"), mid),
            ("41f_note_widget_all_view", Page::NoteWidget("first"), mid),
            ("41g_note_widget_all_view_720", Page::NoteWidget("short"), mid),
            ("41h_note_widget_large_text", Page::NoteWidget("large"), mid),
            ("41i_note_widget_hold_agree", Page::NoteWidget("agree"), mid),
            ("41j_note_widget_whole_view", Page::NoteWidget("whole"), mid),
            ("00_home-daylight", Page::Home, ThemeName::Daylight),
            // Black (P59): the main surfaces (the "every theme" lists below have the rest)
            ("00_home-black", Page::Home, ThemeName::Black),
            ("01_library-black", Page::Library, ThemeName::Black),
            ("10_player-black", Page::Player, ThemeName::Black),
            (
                "12_tiles_tuner-black",
                Page::PlayerAt("tiles_tuner"),
                ThemeName::Black,
            ),
            ("14_controls-black", Page::PlayerControls, ThemeName::Black),
            ("15_paused-black", Page::PlayerAt("paused"), ThemeName::Black),
            (
                "20_settings_display-black",
                Page::Settings("display"),
                ThemeName::Black,
            ),
            ("93_home_amp-black", Page::HomeAmp("play"), ThemeName::Black),
            ("00x_home_warning", Page::HomeWarning, mid),
            (
                "00x_home_warning-daylight",
                Page::HomeWarning,
                ThemeName::Daylight,
            ),
            (
                "02_library_selected-graphite",
                Page::LibrarySelected,
                ThemeName::Graphite,
            ),
            ("10_player-daylight", Page::Player, ThemeName::Daylight),
            ("93_home_amp", Page::HomeAmp("play"), ThemeName::Graphite),
            ("93b_home_amp_hot", Page::HomeAmp("hot"), ThemeName::Graphite),
            ("93c_home_amp_hover", Page::HomeAmp("hover"), ThemeName::Graphite),
            // the amp room: its look is one in every theme (its states are 96_page_...)
            ("94_room", Page::Room("page_ready"), ThemeName::Graphite),
            // recording what you hear (P23.9): the room and the player while recording, paused, saved (the player); the folders
            (
                "95_room_recording",
                Page::Room("page_recording"),
                ThemeName::Graphite,
            ),
            (
                "95b_room_rec_paused",
                Page::Room("page_paused"),
                ThemeName::Graphite,
            ),
            // over a song (P37.1), and with another rig on trial there; Daylight
            ("94rf_room_song", Page::PlayerAt("room_song"), mid),
            ("94rgb_room_song_trial", Page::PlayerAt("room_trial"), mid),
            (
                "94rh_room-daylight",
                Page::Room("page_ready"),
                ThemeName::Daylight,
            ),
            ("96_player_recording", Page::PlayerAt("recording"), mid),
            ("96b_player_rec_paused", Page::PlayerAt("rec_paused"), mid),
            ("96c_player_rec_saved", Page::PlayerAt("rec_saved"), mid),
            (
                "96d_player_recording-daylight",
                Page::PlayerAt("recording"),
                ThemeName::Daylight,
            ),
            // the lamp row's synth guitar and rec keys (P23.11): off is 10_player; on, being prepared
            ("98_player_song_synth", Page::PlayerAt("song_synth"), mid),
            (
                "98b_player_song_synth_prep",
                Page::PlayerAt("song_synth_prep"),
                mid,
            ),
            (
                "98c_player_song_synth-daylight",
                Page::PlayerAt("song_synth"),
                ThemeName::Daylight,
            ),
            (
                "97_settings_library_recordings",
                Page::Settings("library_rec"),
                mid,
            ),
            // the Teacher tile under the pointer (P57.13b): its phrase's lock and − + stepper show
            ("12d_teacher_hover", Page::PlayerAt("teacher_hover"), mid),
            (
                "12d_teacher_hover-daylight",
                Page::PlayerAt("teacher_hover"),
                ThemeName::Daylight,
            ),
        ];
        // each pointer shot straight after the shot of its page, as py_shots.py takes them (later, the player has
        // added plays to Home); only at 1440 x 900, where the Python shots' coordinates are
        let mut pointers: Vec<_> = if target == (1440, 900) {
            POINTER_SHOTS.to_vec()
        } else {
            Vec::new()
        };
        for (name, page) in py {
            plan.push(Shot {
                name: name.into(),
                theme: mid,
                page,
                pointer: None,
            });
            for (name, _, (x, y), down) in pointers.extract_if(.., |p| p.1 == page) {
                plan.push(Shot {
                    name: name.into(),
                    theme: mid,
                    page,
                    pointer: Some((x, y, down)),
                });
            }
        }
        for (name, page, theme) in own {
            plan.push(Shot {
                name: name.into(),
                theme,
                page,
                pointer: None,
            });
        }
        // the Shapes tile (P54.30): RS's shapes, quickRS's, and a part with no RS shapes (RS greyed); every theme;
        // and its panel over the full-screen tab and highway
        let shapes: [(&str, Page); 5] = [
            ("12s_shapes_rs", Page::PlayerAt("shapes_rs")),
            ("12s_shapes_quickrs", Page::PlayerAt("shapes_quickrs")),
            ("12s_shapes_no_rs", Page::PlayerAt("shapes_no_rs")),
            ("12s_shapes_panel_tab", Page::PlayerAt("shapes_panel_tab")),
            ("12s_shapes_panel_hw", Page::PlayerAt("shapes_panel_hw")),
        ];
        for th in ThemeName::ALL {
            for (name, page) in shapes {
                plan.push(Shot {
                    name: if th == mid {
                        name.to_string()
                    } else {
                        format!("{name}-{}", th.key())
                    },
                    theme: th,
                    page,
                    pointer: None,
                });
            }
        }
        // Settings > Tone > NAM captures (P37.15, P54.16): not set up (its setup, each step), set up (the management
        // page); every theme
        if crate::captures::ON {
            let nam: [(&str, Page); 8] = [
                ("20n_settings_nam", Page::Settings("nam_about")),
                ("20n_settings_nam_get", Page::Settings("nam_get")),
                ("20n_settings_nam_songs", Page::Settings("nam_songs")),
                ("20n_settings_nam_songs_yes", Page::Settings("nam_songs_yes")),
                ("20n_settings_nam_done", Page::Settings("nam_done")),
                ("20n_settings_nam_manage", Page::Settings("nam_manage")),
                ("20n_settings_nam_manage_open", Page::Settings("nam_manage_open")),
                ("20n_settings_nam_manage_low", Page::Settings("nam_manage_low")),
            ];
            for th in ThemeName::ALL {
                for (name, page) in nam {
                    plan.push(Shot {
                        name: if th == mid {
                            name.to_string()
                        } else {
                            format!("{name}-{}", th.key())
                        },
                        theme: th,
                        page,
                        pointer: None,
                    });
                }
            }
        }
        // TONE3000 downloads you can see (P38.3): waiting, coming in (a queue), measuring and done, failed; the
        // room's badge, folded and opened
        if crate::captures::ON {
            let dl: [(&str, Page); 7] = [
                ("20t_downloads_waiting", Page::Settings("nam_manage")),
                ("20t_downloads_rows", Page::Settings("nam_manage_low")),
                ("20t_downloads_progress", Page::Settings("nam_manage")),
                ("20t_downloads_done", Page::Home),
                ("20t_downloads_failed", Page::Settings("nam_manage")),
                ("20t_downloads_room", Page::Room("page_ready")),
                ("20t_downloads_room_open", Page::Room("page_ready")),
            ];
            for th in [mid, ThemeName::Daylight] {
                for (name, page) in dl {
                    plan.push(Shot {
                        name: if th == mid {
                            name.to_string()
                        } else {
                            format!("{name}-{}", th.key())
                        },
                        theme: th,
                        page,
                        pointer: None,
                    });
                }
            }
        }
        // P54.33: the full screens' dock: the score, the Shapes panel and the Teacher (P54.28); open, folded, the tab
        // scrolled so its cursor's row is low (the dock goes up); every theme
        for th in ThemeName::ALL {
            for name in [
                "dock_tab",
                "dock_tab_folded",
                "dock_tab_scrolled",
                "dock_hw",
                "dock_hw_folded",
            ] {
                plan.push(Shot {
                    name: if th == mid {
                        format!("13u_{name}")
                    } else {
                        format!("13u_{name}-{}", th.key())
                    },
                    theme: th,
                    page: Page::PlayerAt(name),
                    pointer: None,
                });
            }
        }
        // P54.44: the full-screen tab scrolled up a step at a time, the rows being read coming down to the floating
        // cards until they go up out of the way
        for k in 1..=4 {
            plan.push(Shot {
                name: format!("13u_dock_tab_move{k}"),
                theme: mid,
                page: Page::PlayerAt(
                    [
                        "dock_tab_move1",
                        "dock_tab_move2",
                        "dock_tab_move3",
                        "dock_tab_move4",
                    ][k - 1],
                ),
                pointer: None,
            });
        }
        // P54.37 (layout A): the player's views in every theme: the tab, compact, Both, the highway, the full screen,
        // the tiles and the controls, lyrics under the tab, recording
        for th in ThemeName::ALL {
            for (name, page) in [
                ("99a_player", Page::Player),
                ("99a_tab_compact", Page::PlayerAt("tab_compact")),
                ("99a_tab_both", Page::PlayerAt("tab_both")),
                ("99a_highway", Page::PlayerAt("highway")),
                ("99a_tab_full", Page::PlayerAt("tab_full")),
                ("99a_controls", Page::PlayerControls),
                ("99a_tiles", Page::PlayerAt("tiles_tuner")),
                ("99a_lyrics_tab", Page::PlayerAt("lyrics_tab")),
                ("99a_recording", Page::PlayerAt("recording")),
                ("99a_loop", Page::PlayerSelection),
            ] {
                plan.push(Shot {
                    name: format!("{name}-{}", th.key()),
                    theme: th,
                    page,
                    pointer: None,
                });
            }
        }
        // P60.2: Controls › View scrolled to ON THE HIGHWAY (its look, here as in Settings › Display), every theme
        for th in ThemeName::ALL {
            plan.push(Shot {
                name: if th == mid {
                    "14d_controls_view_hw".to_string()
                } else {
                    format!("14d_controls_view_hw-{}", th.key())
                },
                theme: th,
                page: Page::PlayerAt("controls_view_hw"),
                pointer: None,
            });
        }
        // P54.21: the lyric line under the tab, both and the staff; the full-screen tab's score open and folded; the
        // highway's looks at their ends (soft notes, darker, no glow; bright, lighter, full glow); the highway's lyric band;
        // every theme
        for th in ThemeName::ALL {
            for (name, at) in [
                ("13t_lyrics_tab", "lyrics_tab"),
                ("13t_lyrics_both", "lyrics_both"),
                ("13t_lyrics_staff", "lyrics_staff"),
                ("13t_tab_full_score", "tab_full_score"),
                ("13t_tab_full_folded", "tab_full_folded"),
                ("13t_hwlook_soft", "hwlook_soft"),
                ("13t_hwlook_bright", "hwlook_bright"),
                // the highway's lyric band, in the window and the full screen (with its score)
                ("13t_hw_lyrics", "hw_lyrics"),
                ("13t_hw_lyrics_full", "hw_lyrics_full"),
            ] {
                plan.push(Shot {
                    name: if th == mid {
                        name.to_string()
                    } else {
                        format!("{name}-{}", th.key())
                    },
                    theme: th,
                    page: Page::PlayerAt(at),
                    pointer: None,
                });
            }
        }
        // P54.28: the Teacher tile with a song part-way up and on a chart with one level; its panel on the
        // full-screen tab and highway, open and folded; every theme
        for th in ThemeName::ALL {
            for (name, at) in [
                ("13u_teacher", "teacher"),
                ("13u_teacher_one", "teacher_one"),
                ("13u_tab_full_teacher", "tab_full_teacher"),
                ("13u_tab_full_teacher_folded", "tab_full_teacher_folded"),
                ("13u_hw_full_teacher", "hw_full_teacher"),
                ("13u_hw_full_teacher_folded", "hw_full_teacher_folded"),
            ] {
                plan.push(Shot {
                    name: if th == mid {
                        name.to_string()
                    } else {
                        format!("{name}-{}", th.key())
                    },
                    theme: th,
                    page: Page::PlayerAt(at),
                    pointer: None,
                });
            }
        }
        // P54.29: every background (Midnight), the light highway and RS's stage data in every theme, Display's
        // highway card with From the song's file open
        for b in crate::player::Backdrop::ALL {
            plan.push(Shot {
                name: format!("13u_hwbg_{}", b.key()),
                theme: mid,
                page: Page::PlayerAt(Box::leak(format!("hwbg_{}", b.key()).into_boxed_str())),
                pointer: None,
            });
        }
        for th in ThemeName::ALL {
            let tail = if th == mid {
                String::new()
            } else {
                format!("-{}", th.key())
            };
            for (name, at) in [
                ("13u_hwbg_light", "hwbg_light"),
                ("13u_hwbg_light_full", "hwbg_light_full"),
                ("13v_hwstage_lights", "hwstage_lights"),
                ("13v_hwstage_crowd", "hwstage_crowd"),
                ("13v_hwstage_tones", "hwstage_tones"),
                ("13v_hwstage_sections", "hwstage_sections"),
                ("13v_hwstage_beats", "hwstage_beats"),
                ("13v_hwstage_all", "hwstage_all"),
                ("13v_hwstage_all_light", "hwstage_all_light"),
            ] {
                if th == mid && name == "13u_hwbg_light" {
                    continue; // (made above with the other backgrounds)
                }
                plan.push(Shot {
                    name: format!("{name}{tail}"),
                    theme: th,
                    page: Page::PlayerAt(at),
                    pointer: None,
                });
            }
            plan.push(Shot {
                name: format!("20h_settings_display_hw{tail}"),
                theme: th,
                page: Page::Settings("display_hw"),
                pointer: None,
            });
        }
        for th in [mid, ThemeName::Daylight] {
            plan.push(Shot {
                name: if th == mid {
                    "00w_home_whats_new".to_string()
                } else {
                    format!("00w_home_whats_new-{}", th.key())
                },
                theme: th,
                page: Page::HomeNew,
                pointer: None,
            });
        }
        // the guided guitar setup (P23.8): each step in Settings > Audio, and the first-run prompt, in every theme;
        // the calibration's instructions, measuring and settings, in the setup and on their own (P23.10)
        for th in ThemeName::ALL {
            let tail = if th == mid {
                String::new()
            } else {
                format!("-{}", th.key())
            };
            for (k, step) in [
                ("95", "setup_input"),
                ("95b", "setup_output"),
                ("95c", "setup_level"),
                ("95d", "setup_kind"),
                ("95e", "setup_calibrate"),
                ("95e2", "setup_measure"),
                ("95e3", "setup_settings"),
                ("95e4", "setup_settingsfold"),
                ("95f", "setup_notes"),
                ("95g", "setup_done"),
                ("95g2", "setup_doneleft"),
                ("97", "calibrate_calibrate"),
                ("97b", "calibrate_measure"),
                ("97c", "calibrate_settings"),
            ] {
                plan.push(Shot {
                    name: format!("{k}_{step}{tail}"),
                    theme: th,
                    page: Page::Settings(step),
                    pointer: None,
                });
            }
        }
        // Settings › Library's converter (P54.31): idle, running and done (made up), in every theme
        for th in ThemeName::ALL {
            let tail = if th == mid {
                String::new()
            } else {
                format!("-{}", th.key())
            };
            for (k, what) in [
                ("92", "library_convert"),
                ("92b", "library_convert_running"),
                ("92c", "library_convert_done"),
            ] {
                plan.push(Shot {
                    name: format!("{k}_settings_{}{tail}", what.trim_start_matches("library_")),
                    theme: th,
                    page: Page::Settings(what),
                    pointer: None,
                });
            }
        }
        // the first-time setup (P23.14; three steps and the extras since P54.8): every page, and the guitar setup's
        // steps inside it, in every theme
        for th in ThemeName::ALL {
            let tail = if th == mid {
                String::new()
            } else {
                format!("-{}", th.key())
            };
            for (k, what) in [
                ("90", "look"),
                ("90a", "folders"),
                ("90a2", "folders_keys"),
                ("90a3", "folders_convert"),
                ("90b", "guitar"),
                ("90b2", "guitar_cable"),
                ("90b3", "guitar_turbo"),
                ("90c", "guitar_input"),
                ("90d", "guitar_calibrate"),
                ("90e", "guitar_done"),
                ("90e3", "nam"),
                ("90e4", "nam_yes"),
                ("90g", "widget"),
                ("90i", "done"),
            ] {
                if what.starts_with("nam") && !crate::captures::ON {
                    continue;
                }
                plan.push(Shot {
                    name: format!("{k}_first_setup_{what}{tail}"),
                    theme: th,
                    page: Page::Setup(what),
                    pointer: None,
                });
            }
        }
        // the results card's close key, the page after closing it, and the header's transpose at 0 and +2
        // (P23.12), in every theme
        for th in ThemeName::ALL {
            let tail = if th == mid {
                String::new()
            } else {
                format!("-{}", th.key())
            };
            let mut shots = vec![
                ("30c_results_closed", Page::PlayerAt("results_closed")),
                ("99_header_transpose", Page::Player),
                ("99b_header_transpose_up2", Page::PlayerAt("transpose2")),
            ];
            if th != mid {
                shots.insert(0, ("30_results", Page::Results)); // (midnight's is in the list above)
            }
            for (name, page) in shots {
                plan.push(Shot {
                    name: format!("{name}{tail}"),
                    theme: th,
                    page,
                    pointer: None,
                });
            }
        }
        // P63.5: the amp room's page, in each of its states (its look is one in every theme)
        for what in crate::room::page::shots::ALL {
            plan.push(Shot {
                name: format!("96_{what}"),
                theme: mid,
                page: Page::Room(what),
                pointer: None,
            });
        }
        // the score tile on a streak (P37.7), open and folded: an ember, half way, full heat (P62.8), in every theme
        for th in ThemeName::ALL {
            let tail = if th == mid {
                String::new()
            } else {
                format!("-{}", th.key())
            };
            for what in [
                "streak_12",
                "streak_50",
                "streak_200",
                "streakfold_12",
                "streakfold_50",
                "streakfold_200",
            ] {
                plan.push(Shot {
                    name: format!("37_{what}{tail}"),
                    theme: th,
                    page: Page::PlayerAt(what),
                    pointer: None,
                });
            }
        }
        // the quickRS Widget in every stage (P54.25), in every theme
        let widget: Vec<(String, Page)> = plan
            .iter()
            .filter(|s| matches!(s.page, Page::NoteWidget(_)))
            .map(|s| (s.name.clone(), s.page))
            .collect();
        for th in ThemeName::ALL.into_iter().filter(|t| *t != mid) {
            for (name, page) in &widget {
                plan.push(Shot {
                    name: format!("{name}-{}", th.key()),
                    theme: th,
                    page: *page,
                    pointer: None,
                });
            }
        }
        // takes (P17.11-P17.13): analysing, the result card and "your tab"
        for (name, what) in [
            ("85_take_analysing", "take_analysing"),
            ("85b_take_result", "take_result"),
        ] {
            for th in [ThemeName::Daylight, ThemeName::Graphite, mid] {
                plan.push(Shot {
                    name: if th == mid {
                        name.to_string()
                    } else {
                        format!("{name}-{}", th.key())
                    },
                    theme: th,
                    page: Page::PlayerAt(what),
                    pointer: None,
                });
            }
        }
        if let Some(th) = theme {
            plan.retain(|s| {
                // (the gallery is one shot a theme: the forced theme's is kept)
                let variant = s.page != Page::Gallery
                    && ThemeName::ALL
                        .iter()
                        .any(|t| *t != mid && s.name.ends_with(&format!("-{}", t.key())));
                !variant && (s.page != Page::Gallery || s.theme == th)
            });
            for s in &mut plan {
                s.theme = th;
            }
        }
        // QUICKRS_SHOTS=40_device,20_settings_tone: only the shots whose names contain one of these
        if let Ok(only) = std::env::var("QUICKRS_SHOTS") {
            let want: Vec<&str> = only.split(',').map(str::trim).filter(|w| !w.is_empty()).collect();
            if !want.is_empty() {
                // (a sequence takes the shot named exactly, when there is one: 13l_highway, not its variants)
                let exact = crate::shotclock::seq_env().is_some()
                    && plan.iter().any(|s| want.contains(&s.name.as_str()));
                plan.retain(|s| {
                    if exact {
                        want.contains(&s.name.as_str())
                    } else {
                        want.iter().any(|w| s.name.contains(w))
                    }
                });
            }
        }
        let _ = std::fs::create_dir_all(&dir);
        crate::layoutcheck::turn_on();
        Shots {
            dir,
            target,
            plan,
            i: 0,
            frames: 0,
            since: Instant::now(),
            waiting: false,
            resize_tries: 0,
            seq: crate::shotclock::seq_env(),
            seq_k: None,
        }
    }

    /// A sequence frame's file name.
    fn frame_name(&self, k: u64) -> String {
        if self.plan.len() == 1 {
            format!("frame_{k:05}")
        } else {
            format!("{}_{k:05}", self.plan[self.i].name)
        }
    }

    /// Put the sequence's clock on frame k and ask for it to be captured (the next frame drawn, which reads it).
    fn seq_frame(&mut self, ctx: &egui::Context, k: u64) {
        let Some(&t) = self.seq.as_ref().and_then(|s| s.get(k as usize)) else {
            return;
        };
        crate::shotclock::set(Some(t));
        self.seq_k = Some(k);
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::new(self.frame_name(k))));
        self.waiting = true;
    }

    pub fn current(&self) -> Option<&Shot> {
        self.plan.get(self.i)
    }

    pub fn index(&self) -> Option<usize> {
        (self.i < self.plan.len()).then_some(self.i)
    }

    /// Call at the end of every frame; `ready`: the page has what it shows (the library has been read).
    pub fn step(&mut self, ctx: &egui::Context, ready: bool) {
        ctx.request_repaint();
        let ppp = ctx.pixels_per_point();
        let size = ctx.content_rect().size() * ppp;
        let (tw, th) = (self.target.0 as f32, self.target.1 as f32);
        if ((size.x - tw).abs() > 1.0 || (size.y - th).abs() > 1.0) && self.resize_tries < 120 {
            if self.resize_tries.is_multiple_of(10) {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(egui::vec2(tw / ppp, th / ppp)));
            }
            self.resize_tries += 1;
            self.frames = 0;
            return;
        }
        for ev in ctx.input(|i| i.raw.events.clone()) {
            if let Event::Screenshot { user_data, image, .. } = ev {
                // (other captures, e.g. the backdrop under a panel, aren't ours)
                let Some(name) = user_data
                    .data
                    .as_ref()
                    .and_then(|d| d.downcast_ref::<String>())
                    .cloned()
                else {
                    continue;
                };
                let path = self.dir.join(format!("{name}.png"));
                let [w, h] = image.size;
                let rgba: Vec<u8> = image
                    .pixels
                    .iter()
                    .flat_map(|c| [c.r(), c.g(), c.b(), 255])
                    .collect();
                match image::RgbaImage::from_raw(w as u32, h as u32, rgba).map(|img| img.save(&path)) {
                    Some(Ok(())) => println!("{} ({w}x{h})", path.display()),
                    Some(Err(e)) => eprintln!("{}: {e}", path.display()),
                    None => eprintln!("{}: bad image", path.display()),
                }
                // a sequence: on to its next frame until the last
                if let (Some(k), Some(seq)) = (self.seq_k, &self.seq)
                    && ((k + 1) as usize) < seq.len()
                {
                    self.seq_frame(ctx, k + 1);
                    continue;
                }
                self.seq_k = None;
                crate::shotclock::set(None);
                self.waiting = false;
                self.i += 1;
                self.frames = 0;
            }
        }
        if self.i >= self.plan.len() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if !ready {
            self.frames = 0;
            return;
        }
        if self.frames == 0 {
            self.since = Instant::now();
        }
        self.frames = self.frames.saturating_add(1);
        // pages settle longer: covers decode in the background, rows open up
        let wait = if self.plan[self.i].page == Page::Gallery {
            12
        } else {
            90
        };
        // (and for a time too: 90 frames drawn flat out passed while a row was still opening, D900)
        if self.frames >= wait && self.since.elapsed() >= SETTLE && !self.waiting {
            if self.seq.is_some() {
                self.seq_frame(ctx, 0);
                return;
            }
            let name = self.plan[self.i].name.clone();
            // the layout checker reads this frame's paint lists, the one captured (P54.15, D280)
            crate::layoutcheck::check(ctx, &self.dir.join(format!("{name}.layout.json")));
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::new(name)));
            self.waiting = true;
        }
    }
}
