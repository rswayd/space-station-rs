//! Catalog entries of the station programs whose state lives in [`super::station`]: NT Pay,
//! Lifeline, Custodial Locator, SiliConnect, Bot Remote Controller, Revelation and the
//! maintenance disk programs (Physical Scanner, Spectre-Meter), FaxBond (`super::faxbond`),
//! AmpCheck and NT CIMS (`super::engineering`), Plexagon HR Core (`super::job_management`).

use super::{
    CATEGORY_DEVICE, CATEGORY_ENGINEERING, CATEGORY_EQUIPMENT, CATEGORY_SCIENCE, CATEGORY_SUPPLY,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StationProgram {
    /// `/datum/computer_file/program/nt_pay`.
    NtPay,
    /// `/datum/computer_file/program/radar/lifeline`.
    Lifeline,
    /// `/datum/computer_file/program/radar/custodial_locator`.
    CustodialLocator,
    /// `/datum/computer_file/program/borg_monitor` (SiliConnect).
    BorgMonitor,
    /// `/datum/computer_file/program/robocontrol`.
    RoboControl,
    /// `/datum/computer_file/program/revelation`: Syndicate store only.
    Revelation,
    /// `/datum/computer_file/program/maintenance/phys_scanner`: from a maintenance disk.
    PhysScanner,
    /// `/datum/computer_file/program/maintenance/spectre_meter`: from a maintenance disk.
    SpectreMeter,
    /// `/datum/computer_file/program/budgetorders` (NT Shopping Network): the supply window.
    BudgetOrders,
    /// `/datum/computer_file/program/civilianbounties`.
    CivBounties,
    /// `/datum/computer_file/program/bounty_board`.
    BountyBoard,
    /// `/datum/computer_file/program/science` (Nanotrasen Science Hub): the techweb window.
    ScienceHub,
    /// `/datum/computer_file/program/restock_tracker`.
    RestockTracker,
    /// `/datum/computer_file/program/scipaper_program` (NT Frontier, `crate::science::scipaper`).
    Frontier,
    /// `/datum/computer_file/program/robotact`: a cyborg's built-in computer only
    /// (`super::robotact`).
    Robotact,
    /// `/datum/computer_file/program/contract_uplink` (Syndicate Contractor Uplink): the
    /// contractor tablet's only (`crate::antag::contractor`).
    ContractUplink,
    /// `/datum/computer_file/program/faxbond`.
    FaxBond,
    /// `/datum/computer_file/program/power_monitor` (AmpCheck): the power monitor window.
    PowerMonitor,
    /// `/datum/computer_file/program/supermatter_monitor` (NT CIMS).
    SupermatterMonitor,
    /// `/datum/computer_file/program/ntnet_dos` (`super::dos`): Syndicate store only.
    NtnetDos,
    /// `/datum/computer_file/program/job_management` (Plexagon HR Core,
    /// `super::job_management`).
    JobManagement,
}

impl StationProgram {
    pub const ALL: [Self; 21] = [
        Self::NtPay,
        Self::Lifeline,
        Self::CustodialLocator,
        Self::BorgMonitor,
        Self::RoboControl,
        Self::Revelation,
        Self::PhysScanner,
        Self::SpectreMeter,
        Self::BudgetOrders,
        Self::CivBounties,
        Self::BountyBoard,
        Self::ScienceHub,
        Self::RestockTracker,
        Self::Frontier,
        Self::Robotact,
        Self::ContractUplink,
        Self::FaxBond,
        Self::PowerMonitor,
        Self::SupermatterMonitor,
        Self::NtnetDos,
        Self::JobManagement,
    ];

    pub fn filename(self) -> &'static str {
        match self {
            Self::NtPay => "ntpay",
            Self::Lifeline => "lifeline",
            Self::CustodialLocator => "custodiallocator",
            Self::BorgMonitor => "siliconnect",
            Self::RoboControl => "botkeeper",
            Self::Revelation => "revelation",
            Self::PhysScanner => "phys_scanner",
            Self::SpectreMeter => "spectre_meter",
            Self::BudgetOrders => "orderapp",
            Self::CivBounties => "bountyapp",
            Self::BountyBoard => "bountyboard",
            Self::ScienceHub => "experi_track",
            Self::RestockTracker => "restockapp",
            Self::Frontier => "ntfrontier",
            Self::Robotact => "robotact",
            Self::ContractUplink => "contractor uplink",
            Self::FaxBond => "faxbond",
            Self::PowerMonitor => "ampcheck",
            Self::SupermatterMonitor => "ntcims",
            Self::NtnetDos => "ntn_dos",
            Self::JobManagement => "plexagoncore",
        }
    }

    pub fn filedesc(self) -> &'static str {
        match self {
            Self::NtPay => "Nanotrasen Pay System",
            Self::Lifeline => "Lifeline",
            Self::CustodialLocator => "Custodial Locator",
            Self::BorgMonitor => "SiliConnect",
            Self::RoboControl => "BotKeeper",
            Self::Revelation => "Revelation",
            Self::PhysScanner => "Physical Scanner",
            Self::BudgetOrders => "NT Shopping Network",
            Self::CivBounties => "Civilian Bounties",
            Self::BountyBoard => "Bounty Board Request Network",
            Self::ScienceHub => "Nanotrasen Science Hub",
            Self::RestockTracker => "NT Restock Tracker",
            Self::SpectreMeter => "Spectre-Meter",
            Self::Frontier => "NT Frontier",
            Self::Robotact => "RoboTact",
            Self::ContractUplink => "Syndicate Contractor Uplink",
            Self::FaxBond => "FaxBond",
            Self::PowerMonitor => "AmpCheck",
            Self::SupermatterMonitor => "NT CIMS",
            Self::NtnetDos => "DoS Traffic Generator",
            Self::JobManagement => "Plexagon HR Core",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::NtPay => "money-bill-wave",
            Self::Lifeline => "heartbeat",
            Self::CustodialLocator => "broom",
            Self::BorgMonitor => "project-diagram",
            Self::RoboControl => "robot",
            Self::Revelation => "magnet",
            Self::PhysScanner => "barcode",
            Self::SpectreMeter => "ghost",
            Self::BudgetOrders => "cart-flatbed",
            Self::CivBounties => "boxes-stacked",
            Self::BountyBoard => "hand-holding-usd",
            Self::ScienceHub => "atom",
            Self::RestockTracker => "cash-register",
            Self::Frontier => "paper-plane",
            Self::Robotact => "terminal",
            Self::ContractUplink => "tasks",
            Self::FaxBond => "fax",
            Self::PowerMonitor => "plug",
            Self::SupermatterMonitor => "radiation",
            Self::NtnetDos => "satellite-dish",
            Self::JobManagement => "address-book",
        }
    }

    pub fn extended_desc(self) -> &'static str {
        match self {
            Self::NtPay => {
                "Приложение, которое локально (в вашем секторе) помогает переводить деньги или \
                 отслеживать расходы и прибыль."
            }
            Self::Lifeline => {
                "Эта программа позволяет отслеживать членов экипажа по датчикам их костюма."
            }
            Self::CustodialLocator => {
                "Эта программа позволяет отслеживать оборудование для уборки помещений."
            }
            Self::BorgMonitor => {
                "Эта программа позволяет удаленно отслеживать киборгов станции и отправлять им \
                 сообщения."
            }
            Self::RoboControl => "Программа для удаленного управления ботами станции.",
            Self::Revelation => {
                "Этот вирус может уничтожить жесткий диск системы, на которой он запущен. Он \
                 может быть замаскирован под другую программу, не являющуюся вредоносной. После \
                 запуска он уничтожит систему при следующем использовании."
            }
            Self::PhysScanner => {
                "Эта программа позволяет планшету сканировать физические объекты и выводить \
                 данные на экран."
            }
            Self::SpectreMeter => {
                "Программа, используемая для того, чтобы каким-то образом обнаружить присутствие \
                 призраков поблизости."
            }
            Self::BudgetOrders => {
                "Nanotrasen Shopping Requisition - сетевой интерфейс для закупки поставок с \
                 использованием счета отдела."
            }
            Self::CivBounties => {
                "Nanotrasen Civilian Bounty Requisition Network interface for displaying wanted \
                 items."
            }
            Self::BountyBoard => {
                "Мультиплатформенная сеть для размещения заявок по всей станции, с возможностью \
                 удаленной оплаты."
            }
            Self::ScienceHub => {
                "Подключитесь к внутреннему научному серверу, чтобы помочь в исследованиях на \
                 станции."
            }
            Self::RestockTracker => {
                "Сеть Nanotrasen IoT, в которой перечислены все торговые автоматы, находящиеся на \
                 станции, и насколько хорошо укомплектован каждый из них. Прибыльно!"
            }
            Self::Frontier => {
                "Программное обеспечение для публикации и навигации по научным статьям."
            }
            Self::Robotact => {
                "Встроенное приложение для самостоятельного управления и диагностики киборга."
            }
            Self::ContractUplink => {
                "A standard, Syndicate issued system for handling important contracts while on \
                 the field."
            }
            Self::FaxBond => {
                "A lightweight piece of software designed to decrease fax response time. Will \
                 send a notification as soon as one of connected faxes receives a message. \
                 Recommended by 9 out of 10 CentCom officers."
            }
            Self::PowerMonitor => {
                "Эта программа подключается к датчикам на станции и предоставляет информацию об \
                 электрических системах"
            }
            Self::SupermatterMonitor => {
                "Система мониторинга целостности кристаллов, подключаемая к специально \
                 откалиброванным датчикам суперматерии для получения информации о состоянии \
                 двигателей на основе суперматерии."
            }
            Self::NtnetDos => {
                "Этот продвинутый скрипт может выполнять атаки на квантовые ретрансляторы NTNet. \
                 Системный администратор, вероятно, заметит это. Несколько устройств могут \
                 запускать эту программу вместе против одного реле для усиления эффекта"
            }
            Self::JobManagement => "Программа для просмотра и изменения доступности рабочих мест.",
        }
    }

    pub fn size(self) -> u32 {
        match self {
            Self::FaxBond => 1,
            Self::NtPay | Self::CustodialLocator | Self::PhysScanner => 2,
            Self::RestockTracker | Self::JobManagement => 4,
            Self::Lifeline
            | Self::BorgMonitor
            | Self::CivBounties
            | Self::Robotact
            | Self::SupermatterMonitor => 5,
            Self::PowerMonitor => 8,
            Self::BudgetOrders | Self::BountyBoard | Self::ScienceHub | Self::ContractUplink => 10,
            Self::Frontier => 12,
            Self::RoboControl => 6,
            Self::SpectreMeter => 7,
            Self::Revelation => 13,
            Self::NtnetDos => 20,
        }
    }

    pub fn category(self) -> &'static str {
        match self {
            Self::NtPay
            | Self::Revelation
            | Self::ContractUplink
            | Self::FaxBond
            | Self::NtnetDos => CATEGORY_DEVICE,
            Self::PowerMonitor | Self::SupermatterMonitor => CATEGORY_ENGINEERING,
            Self::BorgMonitor
            | Self::RoboControl
            | Self::ScienceHub
            | Self::Frontier
            | Self::Robotact => CATEGORY_SCIENCE,
            Self::BudgetOrders | Self::CivBounties | Self::BountyBoard | Self::RestockTracker => {
                CATEGORY_SUPPLY
            }
            Self::Lifeline
            | Self::CustodialLocator
            | Self::PhysScanner
            | Self::SpectreMeter
            | Self::JobManagement => CATEGORY_EQUIPMENT,
        }
    }

    /// `PROGRAM_ON_NTNET_STORE`: maintenance programs come only on disks, Revelation only from
    /// the Syndicate store.
    pub fn on_ntnet_store(self) -> bool {
        !matches!(
            self,
            Self::Revelation
                | Self::PhysScanner
                | Self::SpectreMeter
                | Self::Robotact
                | Self::ContractUplink
                | Self::NtnetDos
        )
    }

    /// `PROGRAM_ON_SYNDINET_STORE`: in the hub of an emagged computer.
    pub fn on_syndinet_store(self) -> bool {
        matches!(self, Self::Revelation | Self::NtnetDos)
    }

    /// `can_run_on_flags`: the radars, the spectre meter (`PROGRAM_LAPTOP | PROGRAM_PDA`) and the
    /// physical scanner (`PROGRAM_PDA`) need a portable device.
    pub fn runs_on(self, pda: bool) -> bool {
        match self {
            Self::Lifeline
            | Self::CustodialLocator
            | Self::PhysScanner
            | Self::SpectreMeter
            | Self::BudgetOrders
            | Self::CivBounties
            | Self::Robotact
            | Self::ContractUplink
            | Self::FaxBond => pda,
            // `PROGRAM_CONSOLE`.
            Self::PowerMonitor => !pda,
            _ => true,
        }
    }

    /// `download_access`.
    pub fn download_access(self) -> &'static [&'static str] {
        match self {
            Self::Lifeline => &["medical"],
            Self::CustodialLocator => &["janitor"],
            Self::BorgMonitor => &["robotics"],
            Self::RoboControl => &["robotics"],
            Self::ScienceHub => &["research"],
            Self::Frontier => &["ordnance", "science", "away_science", "atmospherics"],
            Self::PowerMonitor => &["engineering"],
            Self::SupermatterMonitor => &["construction"],
            Self::JobManagement => &["command"],
            _ => &[],
        }
    }

    /// `run_access` (any one of them opens).
    pub fn run_access(self) -> &'static [&'static str] {
        match self {
            Self::ScienceHub => &["command", "research"],
            _ => &[],
        }
    }

    /// Programs that open an existing window with the computer as its machine (the supply
    /// console's `Cargo`, the R&D console's `Techweb`, the power monitor's `PowerMonitor`)
    /// instead of an NtOS screen.
    pub fn launcher(self) -> bool {
        matches!(
            self,
            Self::BudgetOrders | Self::ScienceHub | Self::PowerMonitor
        )
    }

    /// The `/obj/item/disk/computer/maintenance/*` that carries it.
    pub fn from_maintenance_disk(path: &str) -> Option<Self> {
        match path {
            "/obj/item/disk/computer/maintenance/scanner" => Some(Self::PhysScanner),
            "/obj/item/disk/computer/maintenance/spectre_meter" => Some(Self::SpectreMeter),
            _ => None,
        }
    }
}
