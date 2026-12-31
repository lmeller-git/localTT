//! The requests of the client, answered without a server.
//!
//! The routes are those of `localtt_protocol::endpoint`. What only a server with
//! several people has (seats, attached files, the event stream) is not found here.

use localtt_adapter::{
    character::{CharacterFault, CharacterFile, ReadCharacter},
    pdf::PdfFile,
};
use localtt_core::types::{EntityId, FeedEntryId, RefId, Uuid};
use localtt_engine::{
    commands::Command,
    content::{BrowseQuery, ContentFault, ContentKind, ReferenceSource as _, SearchQuery, browse},
    creation::create,
    error::EngineError,
    import::{Carried, ImportedSheet, read_sheet, take_character},
    services,
};
use localtt_protocol::{
    CampaignViewDto,
    CastDto,
    CastPlanDto,
    CatalogEntryDto,
    CharacterDraftDto,
    CommandDto,
    CommandOutcomeDto,
    ContentEntryDto,
    ContentSummaryDto,
    EntityViewDto,
    ErrorCode,
    ErrorResponse,
    FeedPageDto,
    HealthDto,
    HttpStatus,
    ImportedSheetDto,
    LeftOutDto,
    LevelUpDto,
    LevelUpPlanDto,
    NewCharacterDto,
    SheetCheckDto,
    SheetViewDto,
    SourceInfoDto,
    SpellSummaryDto,
    endpoint::Method,
};
use percent_encoding::percent_decode_str;
use serde::{Serialize, de::DeserializeOwned};

use super::Builder;

/// The most hits one search gives, as on the server.
const SEARCH_LIMIT: usize = 100;

impl Builder {
    /// Answers one request: the bytes of a successful response, which are JSON
    /// except for the PDF of a character.
    ///
    /// # Errors
    ///
    /// The refusal that a server would send.
    pub fn answer(
        &mut self,
        method: Method,
        address: &str,
        body: &[u8],
    ) -> Result<Vec<u8>, ErrorResponse> {
        let (path, query) = address.split_once('?').unwrap_or((address, ""));
        let parts: Vec<&str> = path
            .strip_prefix("/api/v1/")
            .ok_or_else(ErrorResponse::not_found)?
            .split('/')
            .collect();
        match method {
            Method::Get => self.get(&parts, query),
            Method::Post => self.post(&parts, body),
            Method::Delete => Err(ErrorResponse::not_found()),
        }
    }

    fn get(&mut self, parts: &[&str], query: &str) -> Result<Vec<u8>, ErrorResponse> {
        match parts {
            ["health"] => json(&HealthDto::new(&self.campaign()?)),
            ["campaign"] => json(&self.campaign()?),
            ["entities"] => {
                let views = services::list_entities(self.state(), self.player);
                json(&all::<_, EntityViewDto>(views))
            }
            ["entities", id] => {
                let view = services::get_entity(self.state(), entity_id(id)?, self.player);
                json(&EntityViewDto::from(engine(view)?))
            }
            ["entities", id, "sheet"] => {
                let rules = self.rules.as_ref();
                let id = entity_id(id)?;
                let sheet = services::derived_sheet(self.state(), rules, id, self.player);
                json(&SheetViewDto::from(engine(sheet)?))
            }
            ["entities", id, "check"] => {
                let rules = self.rules.as_ref();
                let id = entity_id(id)?;
                let check = services::check_sheet(self.state(), rules, id, self.player);
                json(&SheetCheckDto::from(engine(check)?))
            }
            ["entities", id, "export"] => {
                let export = engine(self.export(entity_id(id)?))?;
                json(&LeftOutDto::from(export.left_out))
            }
            ["entities", id, "export", "pdf"] => engine(self.pdf(entity_id(id)?)),
            ["feed"] => {
                let after = parameter(query, "after").map(|after| {
                    let after = after.parse().map_err(|_| ErrorResponse::malformed())?;
                    Ok::<_, ErrorResponse>(FeedEntryId::new(after))
                });
                let limit = limit(query, 100)?;
                let page =
                    services::feed_page(self.state(), self.player, after.transpose()?, limit);
                json(&FeedPageDto::from(page))
            }
            ["reference", "search"] => self.search(query),
            ["reference", "browse"] => {
                let text = parameter(query, "q").unwrap_or_default();
                let kinds = kinds(query)?;
                let query = BrowseQuery {
                    text: &text,
                    kinds: &kinds,
                    dm_only: false,
                };
                let found = content(browse(self.rules.as_ref(), &query))?;
                json(&all::<_, CatalogEntryDto>(found))
            }
            ["reference", "spells"] => {
                let spells = content(self.rules.spells())?;
                json(&all::<_, SpellSummaryDto>(spells))
            }
            ["reference", "sources"] => json(&all::<_, SourceInfoDto>(self.rules.sources())),
            ["reference", "files", ..] => Err(ErrorResponse::not_found()),
            ["reference", id @ ..] => {
                let id = RefId::parse(&id.join("/")).map_err(|_| ErrorResponse::malformed())?;
                let entry = content(self.rules.get(&id))?.ok_or_else(ErrorResponse::not_found)?;
                json(&ContentEntryDto::from(entry))
            }
            _ => Err(ErrorResponse::not_found()),
        }
    }

    fn post(&mut self, parts: &[&str], body: &[u8]) -> Result<Vec<u8>, ErrorResponse> {
        match parts {
            ["commands"] => {
                let command = Command::try_from(read::<CommandDto>(body)?)
                    .map_err(|_| ErrorResponse::unsupported_command())?;
                let outcome = engine(self.execute(&command))?;
                json(&CommandOutcomeDto::from(outcome))
            }
            ["characters", "draft"] => {
                let choices = read::<NewCharacterDto>(body)?.into();
                let draft = create(&choices, self.player, false, self.rules.as_ref());
                json(&CharacterDraftDto::from(engine(draft)?))
            }
            ["entities", id, "cast", "plan"] => {
                let spell = read::<CastDto>(body)?.spell;
                let rules = self.rules.as_ref();
                let id = entity_id(id)?;
                let plan = services::cast_plan(self.state(), rules, id, spell, self.player);
                json(&CastPlanDto::from(engine(plan)?))
            }
            ["entities", id, "level-up"] => {
                let choices = read::<LevelUpDto>(body)?.into();
                let rules = self.rules.as_ref();
                let id = entity_id(id)?;
                let plan = services::level_up_plan(self.state(), rules, id, &choices, self.player);
                json(&LevelUpPlanDto::from(engine(plan)?))
            }
            ["import", "sheet"] => {
                let imported = self.read_pdf(body)?;
                json(&imported.map(ImportedSheetDto::from))
            }
            _ => Err(ErrorResponse::not_found()),
        }
    }

    fn campaign(&self) -> Result<CampaignViewDto, ErrorResponse> {
        engine(services::campaign_view(self.state(), self.player)).map(CampaignViewDto::from)
    }

    fn search(&self, query: &str) -> Result<Vec<u8>, ErrorResponse> {
        let kinds = kinds(query)?;
        let hits = self.rules.search(&SearchQuery {
            text: &parameter(query, "q").unwrap_or_default(),
            kinds: &kinds,
            limit: limit(query, 20)?.min(SEARCH_LIMIT),
        });
        json(&all::<_, ContentSummaryDto>(content(hits)?))
    }

    /// Reads the character a PDF carries, or else a filled-in sheet; `None` for
    /// any other file.
    fn read_pdf(&mut self, pdf: &[u8]) -> Result<Option<ImportedSheet>, ErrorResponse> {
        let Ok(pdf) = PdfFile::read(pdf) else {
            return Ok(None);
        };
        let rules = self.rules.as_ref();
        let Some(ReadCharacter { file, newer }) =
            CharacterFile::from_pdf(&pdf).map_err(|fault| refused(&fault))?
        else {
            return engine(read_sheet(pdf.form_fields(), self.player, rules));
        };
        let character = file.character().clone();
        let copy = self.rev(character.id).map(|_| EntityId::new());
        let imported = take_character(character, Carried { newer }, self.player, copy, rules);
        let imported = engine(imported)?;
        self.opened.insert(imported.sheet.id, file);
        Ok(Some(imported))
    }
}

fn all<T, D: From<T>>(items: Vec<T>) -> Vec<D> {
    items.into_iter().map(D::from).collect()
}

fn json(answer: &impl Serialize) -> Result<Vec<u8>, ErrorResponse> {
    serde_json::to_vec(answer)
        .map_err(|_| ErrorResponse::new(HttpStatus::InternalServerError, ErrorCode::Internal))
}

fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, ErrorResponse> {
    serde_json::from_slice(body).map_err(|_| ErrorResponse::malformed())
}

fn engine<T>(result: Result<T, EngineError>) -> Result<T, ErrorResponse> {
    result.map_err(|error| ErrorResponse::from_engine(&error))
}

fn content<T>(result: Result<T, ContentFault>) -> Result<T, ErrorResponse> {
    result.map_err(|fault| ErrorResponse::from_content(&fault))
}

fn refused(fault: &CharacterFault) -> ErrorResponse {
    let code = match fault {
        CharacterFault::TooNew => ErrorCode::CharacterTooNew,
        _ => ErrorCode::CharacterUnreadable,
    };
    ErrorResponse::new(HttpStatus::BadRequest, code)
}

fn entity_id(raw: &str) -> Result<EntityId, ErrorResponse> {
    Uuid::parse_str(raw)
        .map(EntityId::from_uuid)
        .map_err(|_| ErrorResponse::malformed())
}

fn parameter(query: &str, name: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| percent_decode_str(value).decode_utf8_lossy().into_owned())
    })
}

fn kinds(query: &str) -> Result<Vec<ContentKind>, ErrorResponse> {
    let Some(kinds) = parameter(query, "kind") else {
        return Ok(Vec::new());
    };
    let known = |name: &str| {
        let mut known = ContentKind::ALL.iter().copied();
        known
            .find(|kind| kind.as_str() == name)
            .ok_or_else(ErrorResponse::malformed)
    };
    kinds.split(',').map(known).collect()
}

fn limit(query: &str, default: usize) -> Result<usize, ErrorResponse> {
    match parameter(query, "limit") {
        Some(limit) => limit.parse().map_err(|_| ErrorResponse::malformed()),
        None => Ok(default),
    }
}
